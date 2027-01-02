use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};
use std::sync::OnceLock;

use crate::canvas::{Canvas2d, Rgba};
use crate::character::{
    Accessory, BellStyle, CharacterId, CharacterProfile, EarKind, MouthStyle, OutlineStyle,
    WingStyle,
};
use crate::pose::{EarPose, LimbPose, Pose, RootPose};

const EYEBALL_IRIS_LZ: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/eyeball_iris.rgba.lz"));

struct IrisTex {
    w: usize,
    h: usize,
    /// Premultiplied RGBA bytes lazily decompressed once from `eyeball_iris.rgba.lz`.
    data: Vec<u8>,
}

impl IrisTex {
    fn get() -> Option<&'static Self> {
        static CACHE: OnceLock<Option<IrisTex>> = OnceLock::new();
        CACHE
            .get_or_init(|| {
                let raw = crate::lzss::decompress(EYEBALL_IRIS_LZ)?;
                if raw.len() < 4 {
                    return None;
                }
                let w = u16::from_le_bytes([raw[0], raw[1]]) as usize;
                let h = u16::from_le_bytes([raw[2], raw[3]]) as usize;
                if w == 0 || h == 0 || raw.len() != 4 + w * h * 4 {
                    return None;
                }
                Some(IrisTex {
                    w,
                    h,
                    data: raw[4..].to_vec(),
                })
            })
            .as_ref()
    }

    #[inline]
    fn sample_bilinear(&self, x: f64, y: f64) -> [f64; 4] {
        let max_x = (self.w - 1) as f64;
        let max_y = (self.h - 1) as f64;
        let cx = x.clamp(0.0, max_x);
        let cy = y.clamp(0.0, max_y);
        let x0 = cx.floor() as usize;
        let y0 = cy.floor() as usize;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let fx = cx - x0 as f64;
        let fy = cy - y0 as f64;
        let i00 = (y0 * self.w + x0) * 4;
        let i10 = (y0 * self.w + x1) * 4;
        let i01 = (y1 * self.w + x0) * 4;
        let i11 = (y1 * self.w + x1) * 4;
        let d = &self.data;
        let mut out = [0.0; 4];
        for c in 0..4 {
            let a = d[i00 + c] as f64 + (d[i10 + c] as f64 - d[i00 + c] as f64) * fx;
            let b = d[i01 + c] as f64 + (d[i11 + c] as f64 - d[i01 + c] as f64) * fx;
            out[c] = a + (b - a) * fy;
        }
        out
    }

    /// 5-tap rotated-grid supersampled premultiplied RGBA lookup so the narrow vertical slit pupil
    /// and crisp circular highlight stay sharp and flicker-free across all desktop scales (80%..160%).
    #[inline]
    fn sample_aa(&self, x: f64, y: f64, step: f64) -> [f64; 4] {
        let o = step.clamp(0.30, 2.20);
        let taps: [(f64, f64, f64); 5] = [
            (0.0, 0.0, 2.0),
            (-0.92 * o, -0.38 * o, 1.0),
            (0.92 * o, 0.38 * o, 1.0),
            (0.38 * o, -0.92 * o, 1.0),
            (-0.38 * o, 0.92 * o, 1.0),
        ];
        let mut acc = [0.0; 4];
        let mut ws = 0.0;
        for (dx, dy, w) in taps {
            let s = self.sample_bilinear(x + dx, y + dy);
            for c in 0..4 {
                acc[c] += s[c] * w;
            }
            ws += w;
        }
        let inv = 1.0 / ws;
        [acc[0] * inv, acc[1] * inv, acc[2] * inv, acc[3] * inv]
    }
}

pub const ELEV_DEG: f64 = 22.0;
pub const ELEVATION: f64 = ELEV_DEG * PI / 180.0;

const COL_INK: Rgba = Rgba::from_hex(0x0B0C10);
const COL_AMBER: Rgba = Rgba::from_hex(0xF0C04A);
const COL_GREY: Rgba = Rgba::from_hex(0x8D8D8D);

const ARM_UPPER: f64 = 6.5;
const ARM_FORE: f64 = 6.5;
const LEG_THIGH: f64 = 7.8;
const LEG_SHIN: f64 = 7.8;
const TAIL_N: usize = 10;
const OUTLINE: f64 = 3.1;

#[inline]
pub fn se() -> f64 {
    ELEVATION.sin()
}

#[inline]
pub fn ce() -> f64 {
    ELEVATION.cos()
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[inline]
pub fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

#[inline]
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    v3(a.x - b.x, a.y - b.y, a.z - b.z)
}

#[inline]
fn add(a: Vec3, b: Vec3, s: f64) -> Vec3 {
    v3(a.x + b.x * s, a.y + b.y * s, a.z + b.z * s)
}

#[inline]
fn lerp_v(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    v3(
        a.x + (b.x - a.x) * t,
        a.y + (b.y - a.y) * t,
        a.z + (b.z - a.z) * t,
    )
}

#[inline]
fn bez(a: Vec3, b: Vec3, c: Vec3, t: f64) -> Vec3 {
    let m = 1.0 - t;
    v3(
        m * m * a.x + 2.0 * m * t * b.x + t * t * c.x,
        m * m * a.y + 2.0 * m * t * b.y + t * t * c.y,
        m * m * a.z + 2.0 * m * t * b.z + t * t * c.z,
    )
}

#[inline]
fn dot(a: Vec3, b: Vec3) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

#[inline]
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    v3(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

#[inline]
fn vlen(a: Vec3) -> f64 {
    (a.x * a.x + a.y * a.y + a.z * a.z).sqrt()
}

#[inline]
fn nrm(a: Vec3, fb: Vec3) -> Vec3 {
    let l = vlen(a);
    if l > 1e-9 {
        v3(a.x / l, a.y / l, a.z / l)
    } else {
        fb
    }
}

#[inline]
fn nrm_z(a: Vec3) -> Vec3 {
    nrm(a, v3(0.0, 0.0, 1.0))
}

#[inline]
fn rot(v: Vec3, ax: Vec3, a: f64) -> Vec3 {
    let (s, c) = a.sin_cos();
    let d = dot(ax, v);
    let x = cross(ax, v);
    v3(
        v.x * c + x.x * s + ax.x * d * (1.0 - c),
        v.y * c + x.y * s + ax.y * d * (1.0 - c),
        v.z * c + x.z * s + ax.z * d * (1.0 - c),
    )
}

#[inline]
fn smooth(x: f64, a: f64, b: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[derive(Clone, Copy, Debug)]
pub struct ProjPt {
    pub x: f64,
    pub y: f64,
    pub depth: f64,
}

#[inline]
pub fn project(v: Vec3) -> ProjPt {
    let (s, c) = ELEVATION.sin_cos();
    ProjPt {
        x: v.x,
        y: v.z * s - v.y * c,
        depth: v.z * c + v.y * s,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RootFrame {
    pub rx: f64,
    pub ry: f64,
    pub rz: f64,
    pub pv: f64,
    pub sy_sq: f64,
    pub sxz: f64,
    pub sy: f64,
    pub cy: f64,
    pub sp: f64,
    pub cp: f64,
    pub sr: f64,
    pub cr: f64,
    pub lift: f64,
}

impl RootFrame {
    pub fn new(r: RootPose) -> Self {
        let sy_sq = r.squash.max(0.2);
        let (sy, cy) = r.yaw.sin_cos();
        let (sp, cp) = r.pitch.sin_cos();
        let (sr, cr) = r.roll.sin_cos();
        Self {
            rx: r.x,
            ry: r.y,
            rz: r.z,
            pv: r.pivot_y,
            sy_sq,
            sxz: 1.0 / sy_sq.sqrt(),
            sy,
            cy,
            sp,
            cp,
            sr,
            cr,
            lift: 0.0,
        }
    }

    #[inline]
    fn turn(&self, x: f64, y: f64, z: f64) -> Vec3 {
        let x1 = x * self.cr - y * self.sr;
        let y1 = x * self.sr + y * self.cr;
        let y2 = y1 * self.cp - z * self.sp;
        let z2 = y1 * self.sp + z * self.cp;
        v3(
            x1 * self.cy + z2 * self.sy,
            y2,
            -x1 * self.sy + z2 * self.cy,
        )
    }

    #[inline]
    pub fn pt(&self, p: Vec3) -> Vec3 {
        let q = self.turn(p.x * self.sxz, (p.y - self.pv) * self.sy_sq, p.z * self.sxz);
        v3(q.x + self.rx, q.y + self.ry + self.pv + self.lift, q.z + self.rz)
    }

    #[inline]
    pub fn vec(&self, v: Vec3) -> Vec3 {
        self.turn(v.x * self.sxz, v.y * self.sy_sq, v.z * self.sxz)
    }

    #[inline]
    pub fn dir(&self, v: Vec3) -> Vec3 {
        nrm_z(self.turn(v.x, v.y, v.z))
    }
}

fn ik2(a: Vec3, b: Vec3, l1: f64, l2: f64, pole: Vec3, max_stretch: f64) -> (Vec3, Vec3, f64) {
    let ab = sub(b, a);
    let d0 = vlen(ab);
    if d0 < 1e-6 {
        return (add(a, pole, l1), b, 1.0);
    }
    let dir = v3(ab.x / d0, ab.y / d0, ab.z / d0);
    let max_reach = (l1 + l2) * 0.992;
    let (eff_l1, eff_l2, d, stretch) = if max_stretch > 1.0 && d0 > max_reach {
        let st = (d0 / max_reach).min(max_stretch);
        let d_clamped = max_reach * st;
        (l1 * st, l2 * st, d_clamped, st)
    } else {
        (l1, l2, d0.clamp((l1 - l2).abs() + 0.01, max_reach), 1.0)
    };
    let end = add(a, dir, d);
    let x = (d * d + eff_l1 * eff_l1 - eff_l2 * eff_l2) / (2.0 * d);
    let h = (eff_l1 * eff_l1 - x * x).max(0.0).sqrt();
    let mut bend = add(pole, dir, -dot(pole, dir));
    if vlen(bend) < 1e-5 {
        bend = cross(dir, v3(1.0, 0.0, 0.0));
        if vlen(bend) < 1e-5 {
            bend = cross(dir, v3(0.0, 1.0, 0.0));
        }
    }
    bend = nrm_z(bend);
    (add(add(a, dir, x), bend, h), end, stretch)
}

#[derive(Clone, Copy, Debug)]
pub struct ArmJoint {
    pub shoulder: Vec3,
    pub elbow: Vec3,
    pub hand: Vec3,
    pub stretch: f64,
    pub side: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct LegJoint {
    pub hip: Vec3,
    pub knee: Vec3,
    pub ankle: Vec3,
    pub foot: Vec3,
    pub side: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct EarJoint {
    pub base: Vec3,
    pub tip: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct HeadAxes {
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct TorsoAxes {
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct Skeleton {
    pub root: Vec3,
    pub pelvis: Vec3,
    pub mid: Vec3,
    pub chest: Vec3,
    pub neck: Vec3,
    pub head: Vec3,
    pub ear_l: EarJoint,
    pub ear_r: EarJoint,
    pub arm_l: ArmJoint,
    pub arm_r: ArmJoint,
    pub leg_l: LegJoint,
    pub leg_r: LegJoint,
    pub tail: [Vec3; TAIL_N + 1],
    pub head_axes: HeadAxes,
    pub torso_axes: TorsoAxes,
    pub wing_l_root: Vec3,
    pub wing_r_root: Vec3,
    pub wing_l_tip: Vec3,
    pub wing_r_tip: Vec3,
    pub f: RootFrame,
}

impl Skeleton {
    #[inline]
    pub fn hp(&self, x: f64, y: f64, z: f64) -> Vec3 {
        v3(
            self.head.x + self.head_axes.x.x * x + self.head_axes.y.x * y + self.head_axes.z.x * z,
            self.head.y + self.head_axes.x.y * x + self.head_axes.y.y * y + self.head_axes.z.y * z,
            self.head.z + self.head_axes.x.z * x + self.head_axes.y.z * y + self.head_axes.z.z * z,
        )
    }

    #[inline]
    pub fn tp(&self, origin: Vec3, x: f64, y: f64, z: f64) -> Vec3 {
        v3(
            origin.x + self.torso_axes.x.x * x + self.torso_axes.y.x * y + self.torso_axes.z.x * z,
            origin.y + self.torso_axes.x.y * x + self.torso_axes.y.y * y + self.torso_axes.z.y * z,
            origin.z + self.torso_axes.x.z * x + self.torso_axes.y.z * y + self.torso_axes.z.z * z,
        )
    }
}

pub fn solve(pose: &Pose, ch: CharacterId, _hat_sway: [f64; 3]) -> Skeleton {
    let prof = ch.profile();
    let f = RootFrame::new(pose.root);

    let pel_l = v3(pose.pelvis.x, pose.pelvis.y, pose.pelvis.z);
    let che_l = v3(pose.chest.x, pose.chest.y, pose.chest.z);
    let mid_l = lerp_v(pel_l, che_l, 0.5);
    let head_l = v3(pose.head.x, pose.head.y, pose.head.z);
    let spine_dir = nrm(sub(che_l, pel_l), v3(0.0, 1.0, 0.0));
    // Build lateral `right_l` FIRST from +X so torso basis NEVER flips left-to-right or upside-down
    // even when leaning past horizontal (`chest.y < pelvis.y`, e.g. butt-high `DragPush`)!
    let mut right_l = v3(1.0, 0.0, 0.0);
    right_l = nrm(add(right_l, spine_dir, -dot(right_l, spine_dir)), v3(1.0, 0.0, 0.0));
    let fwd_l = nrm(cross(right_l, spine_dir), v3(0.0, 0.0, 1.0));
    if pose.chest.roll.abs() > 1e-5 {
        right_l = rot(right_l, fwd_l, pose.chest.roll);
    }
    let up_l = nrm(cross(fwd_l, right_l), spine_dir);
    let neck_axis_l = nrm(sub(head_l, che_l), up_l);
    let neck_l = add(che_l, neck_axis_l, 4.2);
    // Smooth `[0..1]` factor when local `pelvis -> chest` spine leans deeply forward (DragPush / ButtWiggle)
    let bent_fwd = smooth(up_l.z, 0.45, 0.85);

    let pelvis = f.pt(pel_l);
    let mid = f.pt(mid_l);
    let chest = f.pt(che_l);
    let neck = f.pt(neck_l);

    let torso_axes = TorsoAxes {
        x: f.dir(right_l),
        y: f.dir(up_l),
        z: f.dir(fwd_l),
    };

    // Head frame
    let h = pose.head;
    let (sy, cy) = h.yaw.sin_cos();
    let (sp, cp) = h.pitch.sin_cos();
    let (sr, cr) = h.roll.sin_cos();
    let hturn = |x: f64, y: f64, z: f64| -> Vec3 {
        let x1 = x * cr - y * sr;
        let y1 = x * sr + y * cr;
        let y2 = y1 * cp - z * sp;
        let z2 = y1 * sp + z * cp;
        v3(x1 * cy + z2 * sy, y2, -x1 * sy + z2 * cy)
    };
    let hx = f.dir(hturn(1.0, 0.0, 0.0));
    let hy = f.dir(hturn(0.0, 1.0, 0.0));
    let hz = f.dir(hturn(0.0, 0.0, 1.0));
    let head = f.pt(v3(h.x, h.y, h.z));

    let hp_fn = |x: f64, y: f64, z: f64| -> Vec3 {
        v3(
            head.x + hx.x * x + hy.x * y + hz.x * z,
            head.y + hx.y * x + hy.y * y + hz.y * z,
            head.z + hx.z * x + hy.z * y + hz.z * z,
        )
    };

    // Arms (elastic stretch enabled for cartoon stretch-arm punch!)
    let solve_arm = |side: f64, ap: LimbPose| -> ArmJoint {
        let (sh_x, sh_y, sh_z) = if prof.is_chubby {
            (15.2, -4.4, 1.4)
        } else {
            (9.5, -4.4, 0.5)
        };
        let sh_l = add(
            add(add(che_l, right_l, side * sh_x), up_l, sh_y),
            fwd_l,
            sh_z,
        );
        let chubby_out = if prof.is_chubby {
            side * 5.6 * (1.0 - smooth(ap.z, 18.0, 34.0))
        } else {
            0.0
        };
        let tgt_l = v3(ap.x + chubby_out, ap.y, ap.z);
        let pole_l = add(
            v3(
                right_l.x * side * 0.7,
                right_l.y * side * 0.7,
                right_l.z * side * 0.7,
            ),
            fwd_l,
            -0.5,
        );
        let (elb_l, end_l, stretch) = ik2(sh_l, tgt_l, ARM_UPPER, ARM_FORE, pole_l, 4.5);
        ArmJoint {
            shoulder: f.pt(sh_l),
            elbow: f.pt(elb_l),
            hand: f.pt(end_l),
            stretch,
            side,
        }
    };
    let arm_l = solve_arm(1.0, pose.arm_l);
    let arm_r = solve_arm(-1.0, pose.arm_r);

    // Legs (bipedal 2-bone IK; allows trailing leg extension up to 1.90x during crouched DragPush)
    let knee_fwd = nrm(lerp_v(fwd_l, v3(0.0, 0.0, 1.0), bent_fwd), v3(0.0, 0.0, 1.0));
    let solve_leg = |side: f64, lp: LimbPose| -> LegJoint {
        let hip_x = if prof.is_chubby { 7.6 } else { 6.4 };
        let hip_l = add(add(pel_l, right_l, side * hip_x), up_l, -2.2);
        let foot_y = lp.y.max(0.0);
        let foot_x = lp.x + if prof.is_chubby { side * 1.2 } else { 0.0 };
        let ankle_l = v3(foot_x, foot_y + 3.2, lp.z);
        let pole_l = add(knee_fwd, right_l, side * 0.12);
        let (knee_l, end_l, _) = ik2(hip_l, ankle_l, LEG_THIGH, LEG_SHIN, pole_l, 1.90);
        LegJoint {
            hip: f.pt(hip_l),
            knee: f.pt(knee_l),
            ankle: f.pt(end_l),
            foot: f.pt(v3(end_l.x, (end_l.y - 3.2).max(0.0), end_l.z)),
            side,
        }
    };
    let leg_l = solve_leg(1.0, pose.leg_l);
    let leg_r = solve_leg(-1.0, pose.leg_r);

    // Ears (character-specific joint positions sharing identical `EarPose { pitch, splay }` channels!)
    let make_ear_joint = |side: f64, ep: EarPose| -> EarJoint {
        match prof.ear_kind {
            EarKind::FloppyDog => {
                let b = hp_fn(side * 18.2, 4.8, -0.8);
                let lift = ep.pitch * 4.5;
                let back = -ep.pitch * 8.0;
                let flare = ep.splay * 7.5;
                let t = hp_fn(side * (29.6 + flare), -10.2 + lift, 0.5 + back);
                EarJoint { base: b, tip: t }
            }
            EarKind::TallFoldedCat => {
                let b = hp_fn(side * 10.8, 13.5, -1.0);
                let back = -ep.pitch * 7.0;
                let drop = -ep.pitch * 4.5;
                let flare = ep.splay * 5.5;
                let t = if side < 0.0 {
                    // Mirrored upright ear with gently bent upper tip
                    hp_fn(-18.8 - flare, 26.2 + drop, 4.2 + back)
                } else {
                    hp_fn(13.4 + flare, 33.4 + drop, -0.6 + back)
                };
                EarJoint { base: b, tip: t }
            }
        }
    };
    let ear_l = make_ear_joint(1.0, pose.ear_l);
    let ear_r = make_ear_joint(-1.0, pose.ear_r);

    // Tail (clear outward-curved puppy tail for Gaetteok, longer S-curve for Doknyang).
    // When local spine bends deeply forward (`bent_fwd` in DragPush/ButtWiggle), smoothly align tail's
    // rear & upward basis with the raised rump (`-up_l` backward, `-fwd_l` upward) so it ALWAYS emerges
    // cleanly behind the butt and curls cheerfully upward instead of kinking down into the floor!
    let tp = pose.tail;
    let seg = prof.tail.len / TAIL_N as f64;
    let mut tail = [Vec3::default(); TAIL_N + 1];
    let t_back_l = nrm(
        lerp_v(
            v3(-fwd_l.x, -fwd_l.y, -fwd_l.z),
            v3(-up_l.x, -up_l.y, -up_l.z),
            bent_fwd,
        ),
        v3(0.0, 0.0, -1.0),
    );
    let t_up_l = nrm(cross(right_l, t_back_l), v3(0.0, 1.0, 0.0));
    let tail_base_l = if prof.tail.s_curve {
        add(add(pel_l, t_back_l, 9.8), t_up_l, -1.0)
    } else if prof.is_chubby {
        // Place Chubby Gaetteok's tail cleanly behind the wide round pelvis!
        add(add(pel_l, t_back_l, 17.4), t_up_l, -1.8)
    } else {
        // Place Gaetteok's tail root cleanly on the outer back surface of the pelvis with generous body clearance
        add(add(pel_l, t_back_l, 11.4), t_up_l, -1.8)
    };
    tail[0] = f.pt(tail_base_l);
    let init_lift = if prof.tail.s_curve {
        tp.lift.sin() * 0.65
    } else {
        // Start mostly horizontal backward (-Z) away from the torso before curving cheerfully upward
        tp.lift.sin() * 0.25
    };
    let mut d = f.dir(add(
        add(t_back_l, t_up_l, init_lift),
        right_l,
        tp.side.sin() * 0.45,
    ));
    let t_up_w = f.dir(t_up_l);
    let mut u = t_up_w;
    for i in 1..=TAIL_N {
        let k = i as f64 / TAIL_N as f64;
        let s = nrm(cross(u, d), torso_axes.x);
        let pitch_curve = if prof.tail.s_curve {
            // Doknyang: graceful dip then curl up into classic S-curve
            let bend = if k < 0.38 { -0.45 } else { 1.35 } + tp.curl_up * 0.45;
            bend / TAIL_N as f64
        } else {
            // Gaetteok: project cleanly backward away from torso first, then curl cheerfully up at outer half
            let bend = if k < 0.45 { -0.08 } else { 1.35 } + tp.curl_up * 0.35;
            bend / TAIL_N as f64
        };
        let sway = (tp.curl_side / TAIL_N as f64)
            + (tp.wave * (tp.phase - 4.0 * k).sin() * 0.25) / TAIL_N as f64;
        d = nrm_z(add(add(d, u, pitch_curve), s, sway));
        u = nrm(add(u, d, -dot(u, d)), t_up_w);
        let mut q = add(tail[i - 1], d, seg);
        let floor_y = pose.root.y.max(0.0) + prof.tail.radius_at(k);
        if tp.ground > 0.0 && q.y < floor_y {
            q.y = mix(q.y, floor_y, tp.ground.clamp(0.0, 1.0));
        }
        tail[i] = q;
    }

    // Wing root & tip positions for bone handles & 3D depth sorting
    let flap_a = pose.wings.flap;
    let spread = pose.wings.spread.clamp(0.3, 1.5);
    let wing_pt = |side: f64| -> (Vec3, Vec3) {
        let (wx, wz) = if prof.is_chubby {
            (10.6, -14.4)
        } else {
            (7.2, -9.2)
        };
        let r_l = add(add(add(che_l, right_l, side * wx), up_l, -2.5), fwd_l, wz);
        let tip_dx = side * (22.0 * spread) * flap_a.cos();
        let tip_dy = -1.5 + 16.0 * spread * flap_a.sin();
        let tip_dz = wz - 5.3 - 3.5 * flap_a.cos().abs();
        let t_l = add(add(add(che_l, right_l, tip_dx), up_l, tip_dy), fwd_l, tip_dz);
        (f.pt(r_l), f.pt(t_l))
    };
    let (wing_l_root, wing_l_tip) = wing_pt(1.0);
    let (wing_r_root, wing_r_tip) = wing_pt(-1.0);

    Skeleton {
        root: v3(pose.root.x, pose.root.y, pose.root.z),
        pelvis,
        mid,
        chest,
        neck,
        head,
        ear_l,
        ear_r,
        arm_l,
        arm_r,
        leg_l,
        leg_r,
        tail,
        head_axes: HeadAxes {
            x: hx,
            y: hy,
            z: hz,
        },
        torso_axes,
        wing_l_root,
        wing_r_root,
        wing_l_tip,
        wing_r_tip,
        f,
    }
}

const MAX_SLICES: usize = 200;
const NDIR: usize = 48;
const PART_BODY: usize = 0;
const PART_ARML: usize = 1;
const PART_ARMR: usize = 2;
const PART_LEGL: usize = 3;
const PART_LEGR: usize = 4;
const PART_TAIL: usize = 5;
const PART_SKULL: usize = 6;
const PART_EARL: usize = 7;
const PART_EARR: usize = 8;
const PAD: f64 = 7.0;
const FAR_VAL: f32 = 30.0;

#[derive(Clone, Copy)]
struct Chain {
    part: usize,
    a: usize,
    b: usize,
    rim: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct DrawOpts {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub character: CharacterId,
    pub wings: WingStyle,
    pub shadow: bool,
    pub outline: bool,
    pub rim: bool,
    pub fx: bool,
    pub view: Option<[f64; 4]>,
    pub accessory: Accessory,
    pub hat_sway: [f64; 3],
    pub outline_style: OutlineStyle,
    pub bell_style: BellStyle,
}

impl DrawOpts {
    pub fn standard(x: f64, y: f64, scale: f64, character: CharacterId, wings: WingStyle) -> Self {
        Self {
            x,
            y,
            scale,
            character,
            wings,
            shadow: true,
            outline: true,
            rim: true,
            fx: true,
            view: None,
            accessory: Accessory::None,
            hat_sway: [0.0; 3],
            outline_style: OutlineStyle::White,
            bell_style: character.profile().collar_bell,
        }
    }

    pub fn with_accessory(mut self, acc: Accessory, sway: [f64; 3]) -> Self {
        self.accessory = acc;
        self.hat_sway = sway;
        self
    }

    pub fn with_outline(mut self, style: OutlineStyle) -> Self {
        self.outline_style = style;
        self
    }

    pub fn with_bell(mut self, bell: BellStyle) -> Self {
        self.bell_style = bell;
        self
    }
}

/// Reusable procedural 3D ellipsoid metaball renderer for bipedal chibi characters (`개떡이` & `독냥이`).
pub struct BipedRig {
    cs: [f64; NDIR],
    sn: [f64; NDIR],
    cu: [f64; MAX_SLICES],
    cv: [f64; MAX_SLICES],
    cw: [f64; MAX_SLICES],
    r2: [f64; MAX_SLICES],
    rad: [f64; MAX_SLICES],
    quu: [f64; MAX_SLICES],
    quv: [f64; MAX_SLICES],
    qvv: [f64; MAX_SLICES],
    ia: [f64; MAX_SLICES],
    ib: [f64; MAX_SLICES],
    ic: [f64; MAX_SLICES],
    gu: [f64; MAX_SLICES],
    gv: [f64; MAX_SLICES],
    sg: [f64; MAX_SLICES],
    part: [u8; MAX_SLICES],
    hh: Vec<f64>,
    n: usize,
    chains: Vec<Chain>,
    gw: usize,
    gh: usize,
    last_gw: usize,
    last_gh: usize,
    gx: f64,
    gy: f64,
    gs: f64,
    cap: usize,
    field: [Vec<f32>; 9],
    part_dirty: [[usize; 4]; 9],
    sum: Vec<f32>,
    tmp: Vec<f32>,
    link: Vec<i32>,
    trace_tmp: Vec<f64>,
    rim_r: Vec<f64>,
    rim_r_tmp: Vec<f64>,
    rim_nx: Vec<f64>,
    rim_ny: Vec<f64>,
    aux_field: Vec<f32>,
    aux_link: Vec<i32>,
}

impl Default for BipedRig {
    fn default() -> Self {
        Self::new()
    }
}

impl BipedRig {
    pub fn new() -> Self {
        let mut cs = [0.0; NDIR];
        let mut sn = [0.0; NDIR];
        for i in 0..NDIR {
            let a = (i as f64 / NDIR as f64) * TAU;
            cs[i] = a.cos();
            sn[i] = a.sin();
        }
        Self {
            cs,
            sn,
            cu: [0.0; MAX_SLICES],
            cv: [0.0; MAX_SLICES],
            cw: [0.0; MAX_SLICES],
            r2: [0.0; MAX_SLICES],
            rad: [0.0; MAX_SLICES],
            quu: [0.0; MAX_SLICES],
            quv: [0.0; MAX_SLICES],
            qvv: [0.0; MAX_SLICES],
            ia: [0.0; MAX_SLICES],
            ib: [0.0; MAX_SLICES],
            ic: [0.0; MAX_SLICES],
            gu: [0.0; MAX_SLICES],
            gv: [0.0; MAX_SLICES],
            sg: [0.0; MAX_SLICES],
            part: [0; MAX_SLICES],
            hh: vec![0.0; MAX_SLICES * NDIR],
            n: 0,
            chains: Vec::with_capacity(16),
            gw: 0,
            gh: 0,
            last_gw: 0,
            last_gh: 0,
            gx: 0.0,
            gy: 0.0,
            gs: 1.0,
            cap: 0,
            field: std::array::from_fn(|_| Vec::new()),
            part_dirty: [[usize::MAX, usize::MAX, 0, 0]; 9],
            sum: Vec::new(),
            tmp: Vec::new(),
            link: Vec::new(),
            trace_tmp: Vec::with_capacity(512),
            rim_r: Vec::with_capacity(256),
            rim_r_tmp: Vec::with_capacity(256),
            rim_nx: Vec::with_capacity(256),
            rim_ny: Vec::with_capacity(256),
            aux_field: Vec::new(),
            aux_link: Vec::new(),
        }
    }

    fn slice(
        &mut self,
        p: usize,
        c: Vec3,
        cxx: f64,
        cxy: f64,
        cxz: f64,
        cyy: f64,
        cyz: f64,
        czz: f64,
    ) {
        let k = self.n;
        if k >= MAX_SLICES {
            return;
        }
        self.n += 1;
        let (se, ce) = ELEVATION.sin_cos();
        let a = cxx;
        let b = cxz * se - cxy * ce;
        let d = czz * se * se - 2.0 * cyz * se * ce + cyy * ce * ce;
        let q = cxz * ce + cxy * se;
        let r = (czz - cyy) * se * ce + cyz * (ce * ce - se * se);
        let f = czz * ce * ce + 2.0 * cyz * se * ce + cyy * se * se;
        let det = (a * d - b * b).max(1e-6);
        let ia = d / det;
        let ib = -b / det;
        let ic = a / det;
        let gu = ia * q + ib * r;
        let gv = ib * q + ic * r;
        self.cu[k] = c.x;
        self.cv[k] = c.z * se - c.y * ce;
        self.cw[k] = c.z * ce + c.y * se;
        self.quu[k] = a;
        self.quv[k] = b;
        self.qvv[k] = d;
        self.ia[k] = ia;
        self.ib[k] = ib;
        self.ic[k] = ic;
        self.gu[k] = gu;
        self.gv[k] = gv;
        self.sg[k] = (f - q * gu - r * gv).max(0.0);
        let rad = (a.max(d) + b.abs()).max(0.0).sqrt();
        self.rad[k] = rad;
        self.r2[k] = rad * rad;
        self.part[k] = p as u8;
    }

    fn add_ell(
        &mut self,
        p: usize,
        c: Vec3,
        e0: Vec3,
        e1: Vec3,
        e2: Vec3,
        r0: f64,
        r1: f64,
        r2: f64,
    ) {
        let s0 = r0 * r0;
        let s1 = r1 * r1;
        let s2 = r2 * r2;
        self.slice(
            p,
            c,
            e0.x * e0.x * s0 + e1.x * e1.x * s1 + e2.x * e2.x * s2,
            e0.x * e0.y * s0 + e1.x * e1.y * s1 + e2.x * e2.y * s2,
            e0.x * e0.z * s0 + e1.x * e1.z * s1 + e2.x * e2.z * s2,
            e0.y * e0.y * s0 + e1.y * e1.y * s1 + e2.y * e2.y * s2,
            e0.y * e0.z * s0 + e1.y * e1.z * s1 + e2.y * e2.z * s2,
            e0.z * e0.z * s0 + e1.z * e1.z * s1 + e2.z * e2.z * s2,
        );
    }

    fn add_sphere(&mut self, p: usize, c: Vec3, r: f64) {
        let q = r * r;
        self.slice(p, c, q, 0.0, 0.0, q, 0.0, q);
    }

    fn build(&mut self, sk: &Skeleton, pose: &Pose, prof: &CharacterProfile, hi: bool) {
        self.n = 0;
        self.chains.clear();

        let tx = sk.torso_axes.x;
        let ty = sk.torso_axes.y;
        let tz = sk.torso_axes.z;

        // 1. Plump bipedal chibi torso (pelvis -> waist -> chest -> neck base)
        let s0 = self.n;
        let torso_steps = if hi { 8 } else { 6 };
        for i in 0..=torso_steps {
            let u = i as f64 / torso_steps as f64;
            let c = bez(sk.pelvis, sk.mid, sk.chest, u);
            let (rx, ry, rz) = if prof.is_chubby {
                // Chubby plush torso (~80% compact chubby scale: visibly plump & cute without overpowering the head!)
                (
                    mix(19.0, 16.8, u) + (PI * u).sin() * 2.55,
                    mix(11.4, 10.0, u),
                    mix(16.5, 14.1, u) + (PI * u).sin() * 2.25,
                )
            } else {
                // Soft pear silhouette matching turnaround: rounder belly/pelvis, gently narrower shoulders
                (
                    mix(12.2, 10.6, u) + (PI * u).sin() * 1.1,
                    mix(10.8, 9.2, u),
                    mix(10.6, 9.6, u) + (PI * u).sin() * 1.0,
                )
            };
            self.add_ell(PART_BODY, c, tx, ty, tz, rx, ry, rz);
        }
        // Short neck connector hidden cleanly behind collar (wider on Chubby Gaetteok)
        if prof.is_chubby {
            self.add_ell(PART_BODY, sk.neck, tx, ty, tz, 11.2, 7.2, 10.6);
        } else {
            self.add_ell(PART_BODY, sk.neck, tx, ty, tz, 8.2, 6.5, 8.0);
        }
        self.chains.push(Chain {
            part: PART_BODY,
            a: s0,
            b: self.n - 1,
            rim: 4,
        });

        // 2. Arms (Left & Right) — stubby rounded arms that stretch elastically during Punch!
        for (part_id, arm) in [(PART_ARML, sk.arm_l), (PART_ARMR, sk.arm_r)] {
            let a0 = self.n;
            let n_seg = if arm.stretch > 1.25 {
                if hi { 9 } else { 7 }
            } else if hi {
                6
            } else {
                4
            };
            // Only balloon into a rubber-hose cartoon boxing fist on forward Punch extensions
            // (never false-trigger on DragPush, ToyPush, Stretch, or Prone poses!)
            let is_punch = arm.stretch > 2.55
                && pose.root.pitch.abs() < 0.40
                && (arm.hand.y - arm.shoulder.y).abs() < 12.0
                && pose.eyes.squint < 0.2
                && pose.eyes.happy < 0.2;
            for i in 0..=n_seg {
                let u = i as f64 / n_seg as f64;
                let p = bez(arm.shoulder, arm.elbow, arm.hand, u);
                let mut r = mix(4.6, 4.1, u) * if prof.is_chubby { 1.08 } else { 1.0 };
                if is_punch {
                    // Elastic rubber-hose stretch tapers slightly mid-arm and balloons into a bold punchy fist!
                    if u > 0.74 {
                        r = mix(3.8, 6.5, (u - 0.74) / 0.26);
                    } else {
                        r *= mix(0.94, 0.78, (PI * (u / 0.78)).sin().max(0.0));
                    }
                }
                self.add_sphere(part_id, p, r);
            }
            self.chains.push(Chain {
                part: part_id,
                a: a0,
                b: self.n - 1,
                rim: 1,
            });
        }

        // 3. Bipedal Legs (Left & Right) — cute stubby rounded chibi legs
        for (part_id, leg) in [(PART_LEGL, sk.leg_l), (PART_LEGR, sk.leg_r)] {
            let l0 = self.n;
            let n_seg = if hi { 6 } else { 4 };
            let foot_c = v3(leg.foot.x, leg.foot.y + 3.4, leg.foot.z);
            for i in 0..=n_seg {
                let u = i as f64 / n_seg as f64;
                let p = bez(leg.hip, leg.knee, foot_c, u);
                let r = mix(5.5, 4.7, u) * if prof.is_chubby { 1.08 } else { 1.0 };
                self.add_sphere(part_id, p, r);
            }
            self.chains.push(Chain {
                part: part_id,
                a: l0,
                b: self.n - 1,
                rim: 1,
            });
        }

        // 4. Tail
        let t0 = self.n;
        for i in 0..=TAIL_N {
            let u = i as f64 / TAIL_N as f64;
            let r = prof.tail.radius_at(u);
            self.add_sphere(PART_TAIL, sk.tail[i], r);
        }
        self.chains.push(Chain {
            part: PART_TAIL,
            a: t0,
            b: self.n - 1,
            rim: 1,
        });

        // 5. Huge Smooth Mochi Oval Chibi Head (pure clean ellipsoid — zero saggy jowl lobes!)
        let hx = sk.head_axes.x;
        let hy = sk.head_axes.y;
        let hz = sk.head_axes.z;
        let sd = prof.skull_dim;
        let h0 = self.n;
        self.add_ell(PART_SKULL, sk.head, hx, hy, hz, sd[0], sd[1], sd[2]);
        if prof.is_chubby {
            // Trimmer overhanging double-chin sphere still cleanly hiding the front collar
            let chin_c = sk.hp(0.0, -12.2, 4.3);
            self.add_ell(PART_SKULL, chin_c, hx, hy, hz, 15.0, 9.6, 13.8);
        }
        self.chains.push(Chain {
            part: PART_SKULL,
            a: h0,
            b: self.n - 1,
            rim: 2,
        });

        // 6. Ears (distinct per character, driven by identical unified `ear_l` / `ear_r` bone channels!)
        for (part_id, side, ep) in [
            (PART_EARL, 1.0, pose.ear_l),
            (PART_EARR, -1.0, pose.ear_r),
        ] {
            let e0 = self.n;
            match prof.ear_kind {
                EarKind::FloppyDog => {
                    // Gaetteok: plush drooping puppy ears slightly back of head centerline matching turnaround!
                    let lift = ep.pitch * 4.5;
                    let back = -ep.pitch * 8.0;
                    let flare = ep.splay * 7.5;
                    let pts: [(f64, f64, f64, f64, f64, f64); 6] = [
                        (18.5, 4.8, -1.8, 4.6, 4.8, 4.2),
                        (22.4 + flare * 0.25, 3.0 + lift * 0.25, -1.6 + back * 0.20, 5.4, 5.8, 4.6),
                        (25.8 + flare * 0.50, -0.5 + lift * 0.50, -1.3 + back * 0.45, 6.0, 6.6, 4.8),
                        (28.2 + flare * 0.75, -4.6 + lift * 0.75, -1.0 + back * 0.72, 6.3, 6.8, 4.9),
                        (29.4 + flare * 0.92, -8.2 + lift * 0.92, -0.7 + back * 0.90, 5.8, 6.0, 4.6),
                        (29.8 + flare, -10.2 + lift, -0.5 + back, 4.6, 4.6, 4.0),
                    ];
                    for &(lx, ly, lz, rx, ry, rz) in &pts {
                        self.add_ell(part_id, sk.hp(side * lx, ly, lz), hx, hy, hz, rx, ry, rz);
                    }
                }
                EarKind::TallFoldedCat => {
                    // Doknyang: broad triangular cat ears (right ear tip gently folded) matching turnaround!
                    let back = -ep.pitch * 7.0;
                    let drop = -ep.pitch * 4.5;
                    let flare = ep.splay * 5.5;
                    if side > 0.0 {
                        // Straight broad cat ear
                        let pts: [(f64, f64, f64, f64, f64, f64); 6] = [
                            (12.0, 13.4, -1.0, 8.4, 6.8, 6.0),
                            (12.6 + flare * 0.20, 17.6 + drop * 0.20, -1.0 + back * 0.20, 7.6, 6.4, 5.4),
                            (13.2 + flare * 0.40, 21.8 + drop * 0.40, -0.9 + back * 0.40, 6.7, 5.8, 4.8),
                            (13.7 + flare * 0.65, 25.8 + drop * 0.65, -0.8 + back * 0.65, 5.6, 5.1, 4.2),
                            (14.0 + flare * 0.85, 29.2 + drop * 0.85, -0.7 + back * 0.85, 4.4, 4.2, 3.6),
                            (14.1 + flare, 31.6 + drop, -0.6 + back, 3.3, 3.3, 3.0),
                        ];
                        for &(lx, ly, lz, rx, ry, rz) in &pts {
                            self.add_ell(part_id, sk.hp(lx, ly, lz), hx, hy, hz, rx, ry, rz);
                        }
                    } else {
                        // Mirrored broad cat ear stem with gently bent plump upper tip
                        let pts: [(f64, f64, f64, f64, f64, f64); 7] = [
                            (-12.0, 13.4, -1.0, 8.4, 6.8, 6.0),
                            (-12.6 - flare * 0.20, 17.6 + drop * 0.20, -1.0 + back * 0.20, 7.6, 6.4, 5.4),
                            (-13.2 - flare * 0.40, 21.8 + drop * 0.40, -0.9 + back * 0.40, 6.7, 5.8, 4.8),
                            (-13.8 - flare * 0.65, 25.4 + drop * 0.65, -0.4 + back * 0.65, 5.6, 5.0, 4.3),
                            (-16.0 - flare * 0.80, 27.0 + drop * 0.80, 1.0 + back * 0.80, 4.6, 4.2, 3.8),
                            (-18.8 - flare * 0.92, 26.4 + drop * 0.92, 2.5 + back * 0.92, 3.8, 3.6, 3.4),
                            (-21.0 - flare, 25.2 + drop, 3.6 + back, 3.1, 3.0, 2.9),
                        ];
                        for &(lx, ly, lz, rx, ry, rz) in &pts {
                            self.add_ell(part_id, sk.hp(lx, ly, lz), hx, hy, hz, rx, ry, rz);
                        }
                    }
                }
            }
            self.chains.push(Chain {
                part: part_id,
                a: e0,
                b: self.n - 1,
                rim: 3,
            });
        }
    }

    fn supports(&mut self, step: usize) {
        for i in 0..self.n {
            let o = i * NDIR;
            let u = self.cu[i];
            let v = self.cv[i];
            let a = self.quu[i];
            let b = self.quv[i];
            let d = self.qvv[i];
            let mut j = 0;
            while j < NDIR {
                let cx = self.cs[j];
                let sy = self.sn[j];
                let q = (a * cx * cx + 2.0 * b * cx * sy + d * sy * sy).max(0.0);
                self.hh[o + j] = u * cx + v * sy + q.sqrt();
                j += step;
            }
        }
    }

    fn setup_grid(&mut self, px: f64) {
        let mut x0 = 1e9_f64;
        let mut y0 = 1e9_f64;
        let mut x1 = -1e9_f64;
        let mut y1 = -1e9_f64;
        for i in 0..self.n {
            let a = self.quu[i].max(0.0).sqrt();
            let b = self.qvv[i].max(0.0).sqrt();
            x0 = x0.min(self.cu[i] - a);
            x1 = x1.max(self.cu[i] + a);
            y0 = y0.min(self.cv[i] - b);
            y1 = y1.max(self.cv[i] + b);
        }
        self.gs = if px > 3.0 {
            0.65
        } else {
            (3.2 / px).clamp(1.0, 1.25)
        };
        self.gx = ((x0 - PAD) / self.gs).floor() * self.gs;
        self.gy = ((y0 - PAD) / self.gs).floor() * self.gs;
        self.gw = (((x1 + PAD - self.gx) / self.gs).ceil() as usize) + 1;
        self.gh = (((y1 + PAD - self.gy) / self.gs).ceil() as usize) + 1;
        let n = self.gw * self.gh;
        if n > self.cap {
            self.cap = ((n as f64) * 1.3).ceil() as usize;
            for f in &mut self.field {
                f.resize(self.cap, FAR_VAL);
            }
            self.sum.resize(self.cap, FAR_VAL);
            self.tmp.resize(self.cap, 0.0);
            self.link.resize(self.cap * 2, -1);
        }
    }

    fn melt(&mut self, part_idx: usize, a: usize, b: usize, step: usize, k: f64) {
        let o1 = a * NDIR;
        let o2 = b * NDIR;
        let c8 = NDIR / 8;
        let mut h_arr = [0.0_f64; NDIR];
        let mut j = 0;
        while j < NDIR {
            h_arr[j] = self.hh[o1 + j].max(self.hh[o2 + j]);
            j += step;
        }
        let x0 = (((-h_arr[NDIR / 2] - PAD - self.gx) / self.gs).floor() as isize)
            .clamp(0, self.gw as isize - 1) as usize;
        let x1 = (((h_arr[0] + PAD - self.gx) / self.gs).ceil() as isize)
            .clamp(0, self.gw as isize - 1) as usize;
        let y0 = (((-h_arr[NDIR * 3 / 4] - PAD - self.gy) / self.gs).floor() as isize)
            .clamp(0, self.gh as isize - 1) as usize;
        let y1 = (((h_arr[NDIR / 4] + PAD - self.gy) / self.gs).ceil() as isize)
            .clamp(0, self.gh as isize - 1) as usize;

        let pd = &mut self.part_dirty[part_idx];
        pd[0] = pd[0].min(x0);
        pd[1] = pd[1].min(y0);
        pd[2] = pd[2].max(x1);
        pd[3] = pd[3].max(y1);

        let (h0, h1, h2, h3, h4, h5, h6, h7) = (
            h_arr[0],
            h_arr[c8],
            h_arr[2 * c8],
            h_arr[3 * c8],
            h_arr[4 * c8],
            h_arr[5 * c8],
            h_arr[6 * c8],
            h_arr[7 * c8],
        );
        let mx = (self.cu[a] + self.cu[b]) * 0.5;
        let my = (self.cv[a] + self.cv[b]) * 0.5;
        let far = (self.quu[a].max(self.qvv[a]) + self.quv[a].abs())
            .max(0.0)
            .sqrt()
            .max(
                (self.quu[b].max(self.qvv[b]) + self.quv[b].abs())
                    .max(0.0)
                    .sqrt(),
            )
            + (self.cu[a] - self.cu[b]).hypot(self.cv[a] - self.cv[b]) * 0.5;

        let f = &mut self.field[part_idx];
        for y in y0..=y1 {
            let v = self.gy + y as f64 * self.gs;
            let vv = (v - my) * (v - my);
            for x in x0..=x1 {
                let u = self.gx + x as f64 * self.gs;
                let q = y * self.gw + x;
                let old = f[q] as f64;
                if old < -7.0 {
                    continue;
                }
                let lim = far + (old + k).min(PAD);
                if lim < 0.0 || (u - mx) * (u - mx) + vv > lim * lim {
                    continue;
                }
                let p = (u + v) * FRAC_1_SQRT_2;
                let m = (v - u) * FRAC_1_SQRT_2;
                let mut best = u - h0;
                let mut at = 0usize;
                for (cand, idx) in [
                    (p - h1, c8),
                    (v - h2, 2 * c8),
                    (m - h3, 3 * c8),
                    (-u - h4, 4 * c8),
                    (-p - h5, 5 * c8),
                    (-v - h6, 6 * c8),
                    (-m - h7, 7 * c8),
                ] {
                    if cand > best {
                        best = cand;
                        at = idx;
                    }
                }
                if best > old + k || best > PAD {
                    continue;
                }
                let next_idx = |idx: usize| if idx + step >= NDIR { 0 } else { idx + step };
                let prev_idx = |idx: usize| if idx >= step { idx - step } else { NDIR - step };
                let jr = next_idx(at);
                let mut r = u * self.cs[jr] + v * self.sn[jr] - h_arr[jr];
                let jl = prev_idx(at);
                let mut l = u * self.cs[jl] + v * self.sn[jl] - h_arr[jl];
                if r > best {
                    let mut guard = 0;
                    while r > best && guard < NDIR {
                        l = best;
                        best = r;
                        at = next_idx(at);
                        let j2 = next_idx(at);
                        r = u * self.cs[j2] + v * self.sn[j2] - h_arr[j2];
                        guard += 1;
                    }
                } else {
                    let mut guard = 0;
                    while l > best && guard < NDIR {
                        r = best;
                        best = l;
                        at = prev_idx(at);
                        let j2 = prev_idx(at);
                        l = u * self.cs[j2] + v * self.sn[j2] - h_arr[j2];
                        guard += 1;
                    }
                }
                let bend = 2.0 * best - l - r;
                if bend > 1e-6 {
                    best += (r - l) * (r - l) / (8.0 * bend);
                }
                if k > 0.0 {
                    let h = (k - (best - old).abs()).max(0.0) / k;
                    f[q] = (best.min(old) - h * h * k * 0.25) as f32;
                } else if best < old {
                    f[q] = best as f32;
                }
            }
        }
    }

    fn soften_buf(
        f: &mut [f32],
        tmp: &mut [f32],
        gw: usize,
        gh: usize,
        times: usize,
        bbox: Option<[usize; 4]>,
    ) {
        let [x0, y0, x1, y1] = bbox.unwrap_or([0, 0, gw.saturating_sub(1), gh.saturating_sub(1)]);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        for _ in 0..times {
            for y in y0..=y1 {
                let o = y * gw + x0;
                let e = y * gw + x1;
                tmp[o] = f[o];
                tmp[e] = f[e];
                for q in (o + 1)..e {
                    tmp[q] = (f[q - 1] + 2.0 * f[q] + f[q + 1]) * 0.25;
                }
            }
            for y in (y0 + 1)..y1 {
                let o = y * gw + x0;
                let e = y * gw + x1;
                for q in o..=e {
                    f[q] = (tmp[q - gw] + 2.0 * tmp[q] + tmp[q + gw]) * 0.25;
                }
            }
        }
    }

    fn trace_buf(
        f: &[f32],
        link: &mut [i32],
        smooth_tmp: &mut Vec<f64>,
        gw: usize,
        gh: usize,
        gx: f64,
        gy: f64,
        gs: f64,
        iso: f32,
        passes: usize,
        bbox: Option<[usize; 4]>,
    ) -> Vec<Vec<f64>> {
        let n = gw * gh;
        let mut out = Vec::new();
        if n == 0 {
            return out;
        }
        let [x0, y0, x1, y1] = bbox.unwrap_or([0, 0, gw.saturating_sub(1), gh.saturating_sub(1)]);
        if x1 <= x0 || y1 <= y0 {
            return out;
        }
        let clear_x1 = (x1 + 1).min(gw - 1);
        let clear_y1 = (y1 + 1).min(gh - 1);
        if bbox.is_some() {
            for y in y0..=clear_y1 {
                let row = y * gw;
                let s0 = (row + x0) * 2;
                let s1 = (row + clear_x1 + 1) * 2;
                link[s0..s1].fill(-1);
            }
        } else {
            link[..(n * 2)].fill(-1);
        }
        for y in y0..y1 {
            let row = y * gw;
            for q in (row + x0)..(row + x1) {
                let m = ((f[q] < iso) as u8)
                    | (((f[q + 1] < iso) as u8) << 1)
                    | (((f[q + gw + 1] < iso) as u8) << 2)
                    | (((f[q + gw] < iso) as u8) << 3);
                if m == 0 || m == 15 {
                    continue;
                }
                let t = (q * 2) as i32;
                let r = ((q + 1) * 2 + 1) as i32;
                let b = ((q + gw) * 2) as i32;
                let l = (q * 2 + 1) as i32;
                match m {
                    1 => link[l as usize] = t,
                    2 => link[t as usize] = r,
                    3 => link[l as usize] = r,
                    4 => link[r as usize] = b,
                    6 => link[t as usize] = b,
                    7 => link[l as usize] = b,
                    8 => link[b as usize] = l,
                    9 => link[b as usize] = t,
                    11 => link[b as usize] = r,
                    12 => link[r as usize] = l,
                    13 => link[r as usize] = t,
                    14 => link[t as usize] = l,
                    5 => {
                        link[l as usize] = t;
                        link[r as usize] = b;
                    }
                    10 => {
                        link[t as usize] = r;
                        link[b as usize] = l;
                    }
                    _ => {}
                }
            }
        }
        for y in y0..=clear_y1 {
            let row = y * gw;
            let s0 = (row + x0) * 2;
            let s1 = (row + clear_x1 + 1) * 2;
            for s in s0..s1 {
                if link[s] < 0 {
                    continue;
                }
                let mut p = Vec::new();
                let mut e = s as i32;
                while e >= 0 && link[e as usize] >= 0 {
                    let eu = e as usize;
                    let q = eu >> 1;
                    let dn = (eu & 1) != 0;
                    let a = f[q];
                    let b = f[if dn { q + gw } else { q + 1 }];
                    let denom = b - a;
                    let t = if denom.abs() > 1e-12 {
                        ((iso - a) / denom).clamp(0.0, 1.0) as f64
                    } else {
                        0.5
                    };
                    let x = (q % gw) as f64;
                    let y = (q / gw) as f64;
                    p.push(gx + (x + if dn { 0.0 } else { t }) * gs);
                    p.push(gy + (y + if dn { t } else { 0.0 }) * gs);
                    let nx = link[eu];
                    link[eu] = -1;
                    e = nx;
                }
                if p.len() < 12 {
                    continue;
                }
                for _ in 0..passes {
                    let m = p.len();
                    smooth_tmp.resize(m, 0.0);
                    for i in 0..m {
                        smooth_tmp[i] = (p[(i + m - 2) % m] + 2.0 * p[i] + p[(i + 2) % m]) * 0.25;
                    }
                    p.copy_from_slice(&smooth_tmp[..m]);
                }
                out.push(p);
            }
        }
        out
    }

    fn curves(ctx: &mut Canvas2d, loops: &[Vec<f64>]) {
        ctx.begin_path();
        for p in loops {
            let m = p.len();
            if m < 4 {
                continue;
            }
            ctx.move_to((p[m - 2] + p[0]) * 0.5, (p[m - 1] + p[1]) * 0.5);
            let mut i = 0;
            while i < m {
                let k = (i + 2) % m;
                ctx.quadratic_curve_to(
                    p[i],
                    p[i + 1],
                    (p[i] + p[k]) * 0.5,
                    (p[i + 1] + p[k + 1]) * 0.5,
                );
                i += 2;
            }
            ctx.close_path();
        }
    }

    fn box_of(&self, p: usize) -> [usize; 4] {
        let mut x0 = 1e9_f64;
        let mut y0 = 1e9_f64;
        let mut x1 = -1e9_f64;
        let mut y1 = -1e9_f64;
        for i in 0..self.n {
            if self.part[i] as usize != p {
                continue;
            }
            let r = self.rad[i];
            x0 = x0.min(self.cu[i] - r);
            x1 = x1.max(self.cu[i] + r);
            y0 = y0.min(self.cv[i] - r);
            y1 = y1.max(self.cv[i] + r);
        }
        if x1 < x0 {
            return [0, 0, 0, 0];
        }
        [
            (((x0 - 4.0 - self.gx) / self.gs).floor() as isize).clamp(0, self.gw as isize - 1)
                as usize,
            (((y0 - 4.0 - self.gy) / self.gs).floor() as isize).clamp(0, self.gh as isize - 1)
                as usize,
            (((x1 + 4.0 - self.gx) / self.gs).ceil() as isize).clamp(0, self.gw as isize - 1)
                as usize,
            (((y1 + 4.0 - self.gy) / self.gs).ceil() as isize).clamp(0, self.gh as isize - 1)
                as usize,
        ]
    }

    fn skin(&mut self, px: f64, step: usize) {
        self.setup_grid(px);
        let n = self.gw * self.gh;
        let grid_changed = self.gw != self.last_gw || self.gh != self.last_gh;
        if grid_changed {
            for p in 0..9 {
                self.field[p][..n].fill(FAR_VAL);
                self.part_dirty[p] = [usize::MAX, usize::MAX, 0, 0];
            }
            self.last_gw = self.gw;
            self.last_gh = self.gh;
        } else {
            for p in 0..9 {
                let [x0, y0, x1, y1] = self.part_dirty[p];
                if x0 <= x1 && y0 <= y1 {
                    let y1c = y1.min(self.gh.saturating_sub(1));
                    let x1c = x1.min(self.gw.saturating_sub(1));
                    let pf = &mut self.field[p];
                    for y in y0..=y1c {
                        let row = y * self.gw;
                        pf[(row + x0)..=(row + x1c)].fill(FAR_VAL);
                    }
                }
                self.part_dirty[p] = [usize::MAX, usize::MAX, 0, 0];
            }
        }
        for ci in 0..self.chains.len() {
            let ch = self.chains[ci];
            if ch.a == ch.b {
                self.melt(ch.part, ch.a, ch.a, step, 0.0);
            } else {
                let k = match ch.part {
                    PART_BODY => 3.5,
                    PART_SKULL => 4.2,
                    PART_EARL | PART_EARR => 2.2,
                    _ => 1.8,
                };
                for i in ch.a..ch.b {
                    self.melt(ch.part, i, i + 1, step, k);
                }
            }
        }
        // Smooth union of all 9 part fields into `self.sum` restricted strictly to each part's dirty bbox!
        self.sum[..n].fill(FAR_VAL);
        let merge_k = [3.0_f32, 2.2, 2.2, 2.0, 2.0, 1.8, 1.8, 2.4, 2.4];
        for p in 0..9 {
            let [x0, y0, x1, y1] = self.part_dirty[p];
            if x0 > x1 || y0 > y1 {
                continue;
            }
            let k = merge_k[p];
            let inv_k = if k > 0.0 { 1.0 / k } else { 0.0 };
            let k_quarter = k * 0.25;
            let pf = &self.field[p];
            for y in y0..=y1 {
                let row = y * self.gw;
                for q in (row + x0)..=(row + x1) {
                    let a = self.sum[q];
                    let b = pf[q];
                    if k > 0.0 {
                        let h = (k - (a - b).abs()).max(0.0) * inv_k;
                        self.sum[q] = a.min(b) - h * h * k_quarter;
                    } else {
                        self.sum[q] = a.min(b);
                    }
                }
            }
        }
        Self::soften_buf(&mut self.sum, &mut self.tmp, self.gw, self.gh, 2, None);
    }

    fn depth_at(&self, u: f64, v: f64, skip_mask: u32) -> f64 {
        let mut best = -1e9_f64;
        for i in 0..self.n {
            if (skip_mask & (1u32 << self.part[i])) != 0 {
                continue;
            }
            let x = u - self.cu[i];
            let y = v - self.cv[i];
            if x * x + y * y > self.r2[i] {
                continue;
            }
            let m = 1.0 - (x * x * self.ia[i] + 2.0 * x * y * self.ib[i] + y * y * self.ic[i]);
            if m > 0.0 {
                let w = self.cw[i] + self.gu[i] * x + self.gv[i] * y + (m * self.sg[i]).sqrt();
                if w > best {
                    best = w;
                }
            }
        }
        best
    }

    /// Ellipsoid silhouette mid-plane depth (without front-hemisphere bulge) for fair ridge-to-ridge
    /// head-over-ear depth comparison so receding drooping ears aren't falsely treated as foreground!
    fn depth_mid_at(&self, u: f64, v: f64, skip_mask: u32) -> f64 {
        let mut best = -1e9_f64;
        for i in 0..self.n {
            if (skip_mask & (1u32 << self.part[i])) != 0 {
                continue;
            }
            let x = u - self.cu[i];
            let y = v - self.cv[i];
            if x * x + y * y > self.r2[i] {
                continue;
            }
            let m = 1.0 - (x * x * self.ia[i] + 2.0 * x * y * self.ib[i] + y * y * self.ic[i]);
            if m > 0.0 {
                let w = self.cw[i] + self.gu[i] * x + self.gv[i] * y;
                if w > best {
                    best = w;
                }
            }
        }
        best
    }

    fn draw_shadow(&self, ctx: &mut Canvas2d, sk: &Skeleton, pose: &Pose) {
        let a = pose.shadow.alpha.clamp(0.0, 1.0);
        if a < 0.01 {
            return;
        }
        let s = pose.shadow.scale.max(0.1);
        // True ground plane is always `y = 0.0` (never shifted underground by negative `root.y` pivot offsets!)
        let floor_y = 0.0;
        let cx_w = (sk.pelvis.x + sk.chest.x) * 0.5;
        let cz_w = (sk.pelvis.z + sk.chest.z) * 0.5;
        let low_y = sk.pelvis.y.min(sk.chest.y);
        let elev_h = (low_y - 12.0).max(0.0);
        let spread = 1.0 + elev_h * 0.012;
        let fade = (1.0 / (1.0 + elev_h * 0.016)).clamp(0.35, 1.0);
        let c = project(v3(cx_w, floor_y, cz_w));
        let rx = 19.0 * s * spread;
        let ry = 11.0 * s * spread * se().max(0.38);
        ctx.save();
        ctx.set_global_alpha(ctx.global_alpha() * a * fade);
        for (mul, al) in [(1.28, 0.055), (1.05, 0.085), (0.80, 0.11)] {
            ctx.begin_path();
            ctx.ellipse(c.x, c.y + 1.0, rx * mul, ry * mul, 0.0, TAU);
            ctx.set_fill_style(Rgba::rgba(14, 16, 24, al));
            ctx.fill();
        }
        ctx.restore();
    }

    /// Draws crisp 3D depth-aware internal contour rims on overlapping limbs/head/ears/tail
    /// (zero blurry cast-shadow smears around the neck/collar, keeping both head and collar crisp!).
    fn draw_rims(&mut self, ctx: &mut Canvas2d, px: f64, prof: &CharacterProfile) {
        let rim_col = Rgba::from_hex(prof.rim_hex);
        let base = (1.0 / px).max(1.15) * if prof.is_light { 1.25 } else { 1.45 };
        for ci in 0..self.chains.len() {
            let ch = self.chains[ci];
            if ch.rim == 0 {
                continue;
            }
            let me = 1u32 << ch.part;
            let ear_mask = (1u32 << PART_EARL) | (1u32 << PART_EARR);
            let arm_mask = (1u32 << PART_ARML) | (1u32 << PART_ARMR);
            let skull_mask = 1u32 << PART_SKULL;
            let skip = if ch.rim == 2 {
                me | ear_mask
            } else if ch.rim == 3 {
                me | skull_mask
            } else if ch.rim == 4 {
                !0u32
            } else {
                me
            };
            let g0 = if ch.rim == 2 {
                6.8
            } else if ch.rim == 3 {
                3.2
            } else {
                0.45
            };
            let g1 = if ch.rim == 2 {
                12.0
            } else if ch.rim == 3 {
                8.5
            } else {
                3.2
            };
            let occ_tol = if ch.rim >= 2 { 0.15 } else { 0.65 };
            ctx.set_fill_style(rim_col);
            ctx.begin_path();
            let bbox = self.box_of(ch.part);
            let loops = Self::trace_buf(
                &self.field[ch.part],
                &mut self.link,
                &mut self.trace_tmp,
                self.gw,
                self.gh,
                self.gx,
                self.gy,
                self.gs,
                0.0,
                3,
                Some(bbox),
            );
            for p in loops {
                let m = p.len() / 2;
                if m < 4 {
                    continue;
                }
                self.rim_r.clear();
                self.rim_r.resize(m, 0.0);
                self.rim_nx.clear();
                self.rim_nx.resize(m, 0.0);
                self.rim_ny.clear();
                self.rim_ny.resize(m, 0.0);
                let mut any = false;
                for i in 0..m {
                    let a = (i + m - 2) % m;
                    let b = (i + 2) % m;
                    let dx = p[b * 2] - p[a * 2];
                    let dy = p[b * 2 + 1] - p[a * 2 + 1];
                    let l = dx.hypot(dy).max(1e-9);
                    let nxi = dy / l;
                    let nyi = -dx / l;
                    self.rim_nx[i] = nxi;
                    self.rim_ny[i] = nyi;
                    let u = p[i * 2];
                    let v = p[i * 2 + 1];
                    let mut w = 0.0;
                    let mut ws = 0.0;
                    for k in ch.a..=ch.b {
                        let x = u - self.cu[k];
                        let y = v - self.cv[k];
                        let z = x.hypot(y) - self.rad[k];
                        if z <= 10.0 {
                            let g = if z > 0.0 {
                                let t = 1.0 + (z / 1.5) * 0.25;
                                let t2 = t * t;
                                1.0 / (t2 * t2)
                            } else {
                                1.0
                            };
                            w += g * (self.cw[k] + self.gu[k] * x + self.gv[k] * y);
                            ws += g;
                        }
                    }
                    if ws < 1e-9 {
                        continue;
                    }
                    w /= ws;
                    // Strictly hide any rim point occluded by a closer foreground part (e.g. ear in front of head,
                    // head in front of back ear/limb, or foreground limb in front of head/torso)!
                    let (occ_here, occ_in, occ_in2) = if ch.rim == 2 {
                        let non_ear = me | ear_mask;
                        let oh = self
                            .depth_at(u, v, non_ear)
                            .max(self.depth_mid_at(u, v, !ear_mask));
                        let oi = self
                            .depth_at(u - nxi * 0.8, v - nyi * 0.8, non_ear)
                            .max(self.depth_mid_at(u - nxi * 0.8, v - nyi * 0.8, !ear_mask));
                        let oi2 = self
                            .depth_at(u - nxi * (base * 0.9), v - nyi * (base * 0.9), non_ear)
                            .max(self.depth_mid_at(
                                u - nxi * (base * 0.9),
                                v - nyi * (base * 0.9),
                                !ear_mask,
                            ));
                        (oh, oi, oi2)
                    } else if ch.rim == 4 {
                        let non_arm = me | arm_mask;
                        let oh = self
                            .depth_at(u, v, non_arm)
                            .max(self.depth_mid_at(u, v, !arm_mask));
                        let oi = self
                            .depth_at(u - nxi * 0.8, v - nyi * 0.8, non_arm)
                            .max(self.depth_mid_at(u - nxi * 0.8, v - nyi * 0.8, !arm_mask));
                        let oi2 = self
                            .depth_at(u - nxi * (base * 0.9), v - nyi * (base * 0.9), non_arm)
                            .max(self.depth_mid_at(
                                u - nxi * (base * 0.9),
                                v - nyi * (base * 0.9),
                                !arm_mask,
                            ));
                        (oh, oi, oi2)
                    } else {
                        let oh = self.depth_at(u, v, me);
                        let oi = self.depth_at(u - nxi * 0.8, v - nyi * 0.8, me);
                        let oi2 = if ch.rim == 3 {
                            self.depth_at(u - nxi * (base * 0.9), v - nyi * (base * 0.9), me)
                        } else {
                            -1e9
                        };
                        (oh, oi, oi2)
                    };
                    if occ_here > w + occ_tol || occ_in > w + occ_tol || occ_in2 > w + occ_tol {
                        continue;
                    }
                    let ux = u + nxi * 0.6;
                    let vy = v + nyi * 0.6;
                    let d = if skip == !0u32 {
                        -1e9
                    } else {
                        self.depth_at(ux, vy, skip)
                    };
                    let iy = (((v - self.gy) / self.gs).round() as isize)
                        .clamp(0, self.gh as isize - 1) as usize;
                    let ix = (((u - self.gx) / self.gs).round() as isize)
                        .clamp(0, self.gw as isize - 1) as usize;
                    let deep = -self.sum[iy * self.gw + ix] as f64;
                    let mut best_rim = 0.0_f64;
                    if d > -1e8 && d < w + 0.6 {
                        best_rim = smooth(w - d, g0, g1);
                    }
                    // Depth-gated Head <-> Ear & Torso -> Far-Arm internal contours (strictly occluded above!)
                    if ch.rim == 2 {
                        let d_ear = self.depth_mid_at(ux, vy, !ear_mask);
                        if d_ear > -1e8 && d_ear < w + 0.6 {
                            let (ge0, ge1) = match prof.ear_kind {
                                EarKind::FloppyDog => (1.42, 2.55),
                                EarKind::TallFoldedCat => (5.2, 9.5),
                            };
                            best_rim = best_rim.max(smooth(w - d_ear, ge0, ge1));
                        }
                    } else if ch.rim == 3 {
                        let d_skull = self.depth_at(ux, vy, !skull_mask);
                        if d_skull > -1e8 && d_skull < w + 0.6 {
                            let (gs0, gs1) = match prof.ear_kind {
                                EarKind::FloppyDog => (1.6, 5.2),
                                EarKind::TallFoldedCat => (3.5, 8.0),
                            };
                            best_rim = best_rim.max(smooth(w - d_skull, gs0, gs1));
                        }
                    } else if ch.rim == 4 {
                        let d_arm = self.depth_mid_at(ux, vy, !arm_mask);
                        if d_arm > -1e8 && d_arm < w + 0.6 {
                            best_rim = best_rim.max(smooth(w - d_arm, 2.0, 5.2));
                        }
                    }
                    if best_rim > 0.0 {
                        let rv = best_rim * smooth(deep, 0.45, 1.9);
                        self.rim_r[i] = rv;
                        if rv > 0.0 {
                            any = true;
                        }
                    }
                }
                if !any {
                    continue;
                }
                self.rim_r_tmp.resize(m, 0.0);
                for _ in 0..2 {
                    for i in 0..m {
                        self.rim_r_tmp[i] = (self.rim_r[(i + m - 1) % m]
                            + self.rim_r[i] * 2.0
                            + self.rim_r[(i + 1) % m])
                            * 0.25;
                    }
                    self.rim_r[..m].copy_from_slice(&self.rim_r_tmp[..m]);
                }
                let mut i = 0;
                while i < m {
                    if self.rim_r[i] <= 0.04 {
                        i += 1;
                        continue;
                    }
                    let mut e = i;
                    let mut len_acc = 0.0;
                    let mut top = 0.0_f64;
                    while e < m && self.rim_r[e] > 0.04 {
                        let b = (e + 1) % m;
                        len_acc += (p[b * 2] - p[e * 2]).hypot(p[b * 2 + 1] - p[e * 2 + 1]);
                        top = top.max(self.rim_r[e]);
                        e += 1;
                    }
                    if len_acc > 3.8 && top > 0.20 {
                        for k in i..e {
                            if k == i {
                                ctx.move_to(p[k * 2], p[k * 2 + 1]);
                            } else {
                                ctx.line_to(p[k * 2], p[k * 2 + 1]);
                            }
                        }
                        for k in (i..e).rev() {
                            let q = self.rim_r[k] * base;
                            ctx.line_to(
                                p[k * 2] - self.rim_nx[k] * q,
                                p[k * 2 + 1] - self.rim_ny[k] * q,
                            );
                        }
                        ctx.close_path();
                    }
                    i = e;
                }
            }
            ctx.fill();
        }
    }

    /// Renders Doknyang's soft sculpted inner-ear shadows and a clean subtle fold-tip crease
    /// (zero vertical stroke lines inside the ears!).
    fn draw_ear_details(
        &self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        prof: &CharacterProfile,
        fur_loops: &[Vec<f64>],
    ) {
        if prof.ear_kind != EarKind::TallFoldedCat {
            return;
        }
        let view_dir = v3(0.0, se(), ce());
        let front_f = dot(sk.head_axes.z, view_dir);
        let base_a = ctx.global_alpha();

        ctx.save();
        Self::curves(ctx, fur_loops);
        ctx.clip();
        ctx.set_round_caps_joins();

        let visible_on_part = |q: ProjPt, part: usize| -> bool {
            let occ = self.depth_at(q.x, q.y, 1u32 << part);
            occ < q.depth + 0.8
        };

        if front_f > 0.08 {
            let al = smooth(front_f, 0.08, 0.36);

            // Straight left ear (PART_EARL): soft recessed dark inner ear hollow only (NO vertical rim stroke!)
            let l_pts = [
                project(sk.hp(11.6, 16.4, 3.4)),
                project(sk.hp(15.6, 21.2, 2.8)),
                project(sk.hp(14.0, 28.4, 2.2)),
                project(sk.hp(10.0, 22.0, 2.8)),
            ];
            if l_pts.iter().all(|&q| visible_on_part(q, PART_EARL)) {
                ctx.set_global_alpha(base_a * al * 0.78);
                ctx.set_fill_style(Rgba::from_hex(0x13151A));
                ctx.begin_path();
                ctx.move_to(l_pts[0].x, l_pts[0].y);
                for p in &l_pts[1..] {
                    ctx.line_to(p.x, p.y);
                }
                ctx.close_path();
                ctx.fill();
            }

            // Mirrored bent-tip right ear (PART_EARR): soft inner hollow matching left ear + gentle tip-bend crease
            let r_hollow = [
                project(sk.hp(-11.6, 16.4, 3.4)),
                project(sk.hp(-10.0, 22.0, 2.8)),
                project(sk.hp(-14.2, 23.8, 2.8)),
                project(sk.hp(-15.6, 19.2, 2.8)),
            ];
            if r_hollow.iter().all(|&q| visible_on_part(q, PART_EARR)) {
                ctx.set_global_alpha(base_a * al * 0.82);
                ctx.set_fill_style(Rgba::from_hex(0x13151A));
                ctx.begin_path();
                ctx.move_to(r_hollow[0].x, r_hollow[0].y);
                for p in &r_hollow[1..] {
                    ctx.line_to(p.x, p.y);
                }
                ctx.close_path();
                ctx.fill();
            }

            // Subtle short curved crease directly under the gently bent ear tip
            let tip_crease = [
                project(sk.hp(-12.2, 24.4, 1.8)),
                project(sk.hp(-16.2, 24.8, 3.2)),
                project(sk.hp(-20.0, 23.4, 4.4)),
            ];
            if tip_crease.iter().all(|&q| visible_on_part(q, PART_EARR)) {
                ctx.set_global_alpha(base_a * al * 0.75);
                ctx.set_stroke_style(Rgba::from_hex(prof.rim_hex));
                ctx.set_line_width(1.25);
                ctx.begin_path();
                ctx.move_to(tip_crease[0].x, tip_crease[0].y);
                ctx.quadratic_curve_to(
                    tip_crease[1].x,
                    tip_crease[1].y,
                    tip_crease[2].x,
                    tip_crease[2].y,
                );
                ctx.stroke();
            }
        }

        ctx.restore();
    }

    /// Shared 3D collar coordinate basis `(center, col_x, neck_up, col_z)` anchored at the neck.
    #[inline]
    fn collar_frame(sk: &Skeleton) -> (Vec3, Vec3, Vec3, Vec3) {
        let center = lerp_v(sk.chest, sk.neck, 0.28);
        let neck_up = nrm(sub(sk.head, sk.chest), sk.torso_axes.y);
        let col_x = nrm(
            add(sk.torso_axes.x, neck_up, -dot(sk.torso_axes.x, neck_up)),
            sk.torso_axes.x,
        );
        let col_z = nrm(cross(col_x, neck_up), sk.torso_axes.z);
        (center, col_x, neck_up, col_z)
    }

    /// Renders a clean, snug 3D neck collar band clipped strictly inside `fur_loops`,
    /// with pixel-exact 3D Z-buffer occlusion against tail, ears, arms, legs, and head
    /// (zero round-cap bleed onto Doknyang's tail or Gaetteok's floppy ears!).
    fn draw_collar(
        &self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        prof: &CharacterProfile,
        fur_loops: &[Vec<f64>],
    ) {
        let (center, col_x, _neck_up, col_z) = Self::collar_frame(sk);
        let center_d = project(center).depth;
        let (rx, rz) = if prof.is_chubby {
            (11.6, 11.0)
        } else {
            (9.8, 9.4)
        };
        const N: usize = 48;
        let skip_body_and_skull = (1u32 << PART_BODY) | (1u32 << PART_SKULL);
        let only_skull_skip = !(1u32 << PART_SKULL);

        let mut pts = Vec::with_capacity(N);
        let mut front = Vec::with_capacity(N);
        let mut u_min = f64::INFINITY;
        let mut u_max = f64::NEG_INFINITY;
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        for i in 0..N {
            let a = (i as f64 / N as f64) * TAU;
            let p3 = add(add(center, col_x, a.cos() * rx), col_z, a.sin() * rz);
            let q = project(p3);
            let is_f = q.depth >= center_d - 0.8;
            if is_f {
                u_min = u_min.min(q.x);
                u_max = u_max.max(q.x);
                v_min = v_min.min(q.y);
                v_max = v_max.max(q.y);
            }
            pts.push(q);
            front.push(is_f);
        }

        // Collect contiguous front-facing arcs around the neck
        let mut runs: Vec<Vec<ProjPt>> = Vec::new();
        let mut cur: Vec<ProjPt> = Vec::new();
        for i in 0..N {
            if front[i] {
                cur.push(pts[i]);
            } else if !cur.is_empty() {
                runs.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            if !runs.is_empty() && front[0] {
                cur.extend_from_slice(&runs[0]);
                runs[0] = cur;
            } else {
                runs.push(cur);
            }
        }
        if runs.is_empty() || !u_min.is_finite() {
            return;
        }

        // Compute screen pixel bounding box around front collar arcs to save foreground pixels
        let [sx, ky, kx, sy, tx, ty] = ctx.current_transform();
        let det = sx * sy - kx * ky;
        let pad = 3.2;
        let corners = [
            (u_min - pad, v_min - pad),
            (u_max + pad, v_min - pad),
            (u_max + pad, v_max + pad),
            (u_min - pad, v_max + pad),
        ];
        let mut px_min = f64::INFINITY;
        let mut py_min = f64::INFINITY;
        let mut px_max = f64::NEG_INFINITY;
        let mut py_max = f64::NEG_INFINITY;
        for (cu, cv) in corners {
            let px = sx * cu + kx * cv + tx;
            let py = ky * cu + sy * cv + ty;
            px_min = px_min.min(px);
            py_min = py_min.min(py);
            px_max = px_max.max(px);
            py_max = py_max.max(py);
        }
        let pw = ctx.width() as usize;
        let ph = ctx.height() as usize;
        let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
        let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
        let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
        let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;
        let bw = x1.saturating_sub(x0);
        let bh = y1.saturating_sub(y0);

        let mut saved = Vec::new();
        if bw > 0 && bh > 0 && det.abs() > 1e-8 {
            ctx.copy_rect_rgba(x0, y0, bw, bh, &mut saved);
        }

        ctx.save();
        Self::curves(ctx, fur_loops);
        ctx.clip();
        ctx.set_round_caps_joins();
        ctx.set_stroke_style(Rgba::from_hex(prof.collar_hex));
        ctx.set_line_width(3.4);
        for run in &runs {
            if run.len() < 2 {
                continue;
            }
            ctx.begin_path();
            ctx.move_to(run[0].x, run[0].y);
            for p in &run[1..] {
                ctx.line_to(p.x, p.y);
            }
            ctx.stroke();
        }
        ctx.restore();

        // Pixel-exact 3D occlusion restore: tail, ears, arms, legs, and overhanging head cleanly cover the collar!
        if bw > 0 && bh > 0 && !saved.is_empty() && det.abs() > 1e-8 {
            let inv_det = 1.0 / det;
            let mut mask = vec![0u8; bw * bh];
            for ly in 0..bh {
                let py = (y0 + ly) as f64 + 0.5;
                for lx in 0..bw {
                    let px = (x0 + lx) as f64 + 0.5;
                    let dx = px - tx;
                    let dy = py - ty;
                    let u = (sy * dx - kx * dy) * inv_det;
                    let v = (-ky * dx + sx * dy) * inv_det;

                    // Find closest point along the front collar segments & its exact 3D depth
                    let mut best_d2 = f64::INFINITY;
                    let mut col_depth = -1e9_f64;
                    for run in &runs {
                        for seg in run.windows(2) {
                            let a = seg[0];
                            let b = seg[1];
                            let vx = b.x - a.x;
                            let vy = b.y - a.y;
                            let l2 = vx * vx + vy * vy;
                            let t = if l2 > 1e-8 {
                                (((u - a.x) * vx + (v - a.y) * vy) / l2).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let qx = a.x + vx * t;
                            let qy = a.y + vy * t;
                            let d2 = (u - qx) * (u - qx) + (v - qy) * (v - qy);
                            if d2 < best_d2 {
                                best_d2 = d2;
                                col_depth = a.depth + (b.depth - a.depth) * t;
                            }
                        }
                    }
                    if best_d2 > 3.0 * 3.0 {
                        continue;
                    }
                    // Tail, ears, arms, legs strictly occlude the collar whenever closer in 3D depth
                    let occ_other = self.depth_at(u, v, skip_body_and_skull);
                    let m_other = if occ_other > -1e8 {
                        smooth(occ_other - col_depth, -0.15, 1.0)
                    } else {
                        0.0
                    };
                    // Head & overhanging double-chin occlude the collar cleanly whenever in front of the neck
                    let occ_skull = self.depth_at(u, v, only_skull_skip);
                    let m_skull = if occ_skull > -1e8 {
                        if prof.is_chubby {
                            smooth(occ_skull - col_depth, 0.1, 1.2)
                        } else {
                            smooth(occ_skull - col_depth, 1.8, 3.2)
                        }
                    } else {
                        0.0
                    };
                    let m = m_other.max(m_skull);
                    if m > 0.002 {
                        mask[ly * bw + lx] = (m * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            ctx.blend_saved_rect_with_mask(x0, y0, bw, bh, &saved, &mask);
        }
    }

    /// Renders the per-character collar ornament (`None`, metallic `Silver`/`Gold` bell, or
    /// Doknyang-exclusive 3D sculpted crimson `Necktie`) with pixel-exact 3D Z-buffer occlusion.
    fn draw_collar_bell(
        &self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        prof: &CharacterProfile,
        bell_style: BellStyle,
        hat_sway: [f64; 3],
        sticker_col: Option<Rgba>,
        outline_only: bool,
    ) {
        match bell_style {
            BellStyle::None => return,
            BellStyle::Necktie => {
                self.draw_collar_necktie(ctx, sk, prof, hat_sway, sticker_col, outline_only);
                return;
            }
            BellStyle::Silver | BellStyle::Gold => {}
        }
        let is_silver = bell_style == BellStyle::Silver;
        let is_doknyang = !prof.is_light;
        let (center, col_x, neck_up, col_z) = Self::collar_frame(sk);
        let rz = if prof.is_chubby { 13.6 } else { 9.4 };
        let (r_bell, r_clasp, bell_z_off, bell_y_off, clasp_z_off) = if is_doknyang {
            (4.02, 1.36, 2.35, -4.20, 1.32)
        } else if prof.is_chubby {
            (3.05, 1.12, 3.20, -4.90, 1.60)
        } else {
            (3.05, 1.12, 1.85, -3.30, 1.15)
        };
        let bell_c = add(add(center, col_z, rz + bell_z_off), neck_up, bell_y_off);
        let clasp_c = add(add(center, col_z, rz + clasp_z_off), neck_up, -0.35);
        let q_bell = project(bell_c);
        let q_clasp = project(clasp_c);

        if outline_only {
            let Some(sc) = sticker_col else {
                return;
            };
            // Only emit sticker outline when the bell is visible from the camera (never phantom-bulging in back views)
            let q_front = project(add(bell_c, col_z, r_bell * 0.85));
            let occ_c = self.depth_at(q_bell.x, q_bell.y, 0);
            let occ_f = self.depth_at(q_front.x, q_front.y, 0);
            let vis_c = occ_c < -1e8 || q_bell.depth + r_bell >= occ_c - 0.4;
            let vis_f = occ_f < -1e8 || q_front.depth + r_bell * 0.3 >= occ_f - 0.4;
            if vis_c || vis_f {
                ctx.save();
                ctx.set_fill_style(sc);
                ctx.begin_path();
                ctx.arc(q_bell.x, q_bell.y, r_bell + OUTLINE, 0.0, TAU);
                ctx.fill();
                ctx.restore();
            }
            return;
        }

        let [sx, ky, kx, sy, tx, ty] = ctx.current_transform();
        let det = sx * sy - kx * ky;
        if det.abs() <= 1e-8 {
            return;
        }
        let inv_det = 1.0 / det;
        let px_scale = sx.hypot(ky).max(0.1);
        let aa_rig = (0.72 / px_scale).clamp(0.14, 0.85);

        let u_min = (q_bell.x - r_bell).min(q_clasp.x - r_clasp) - 1.2;
        let u_max = (q_bell.x + r_bell).max(q_clasp.x + r_clasp) + 1.2;
        let v_min = (q_bell.y - r_bell).min(q_clasp.y - r_clasp) - 1.2;
        let v_max = (q_bell.y + r_bell).max(q_clasp.y + r_clasp) + 1.2;
        let corners = [
            (u_min, v_min),
            (u_max, v_min),
            (u_max, v_max),
            (u_min, v_max),
        ];
        let mut px_min = f64::INFINITY;
        let mut py_min = f64::INFINITY;
        let mut px_max = f64::NEG_INFINITY;
        let mut py_max = f64::NEG_INFINITY;
        for (cu, cv) in corners {
            let px = sx * cu + kx * cv + tx;
            let py = ky * cu + sy * cv + ty;
            px_min = px_min.min(px);
            py_min = py_min.min(py);
            px_max = px_max.max(px);
            py_max = py_max.max(py);
        }
        let pw = ctx.width() as usize;
        let ph = ctx.height() as usize;
        let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
        let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
        let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
        let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let (se_v, ce_v) = ELEVATION.sin_cos();
        // Matching upper-front-left studio key light & metallic half-vector
        let lx = -0.34_f64;
        let ly = 0.56_f64;
        let lz = 0.755_f64;
        let hx = -0.185_f64;
        let hy = 0.305_f64;
        let hz = 0.934_f64;
        let g_alpha = ctx.global_alpha();
        let data = ctx.pixmap.data_mut();

        let shade_bell = |snx: f64, sny: f64, snz: f64, is_bell: bool| -> (f64, f64, f64) {
            let ndl = snx * lx + sny * ly + snz * lz;
            let wrap = (ndl * 0.56 + 0.44).clamp(0.0, 1.0);
            let s = wrap.powf(0.88);
            let ndh = (snx * hx + sny * hy + snz * hz).max(0.0);
            let is_light_gold = !is_silver && prof.is_light;
            let spec_broad = ndh.powf(if is_light_gold { 8.0 } else { 7.5 })
                * if is_silver {
                    0.38
                } else if is_light_gold {
                    0.27
                } else {
                    0.34
                };
            let spec_sharp = ndh.powf(if is_light_gold { 36.0 } else { 32.0 })
                * if is_silver {
                    0.92
                } else if is_light_gold {
                    0.76
                } else {
                    0.88
                };
            let bounce = (snx * 0.42 - sny * 0.74 + snz * 0.22)
                .max(0.0)
                .powf(2.0)
                * (1.0 - snz).clamp(0.0, 1.0)
                * if is_light_gold { 0.28 } else { 0.36 };

            let (mut r, mut g, mut b) = if is_silver {
                // Cool lustrous metallic silver ramp: steel shadow -> bright silver -> icy chrome highlight
                let (base_r, base_g, base_b) = if s < 0.55 {
                    let k = s / 0.55;
                    (
                        mix(116.0, 198.0, k),
                        mix(124.0, 206.0, k),
                        mix(138.0, 218.0, k),
                    )
                } else {
                    let k = (s - 0.55) / 0.45;
                    (
                        mix(198.0, 240.0, k),
                        mix(206.0, 244.0, k),
                        mix(218.0, 250.0, k),
                    )
                };
                (
                    base_r + spec_broad * 90.0 + spec_sharp * 220.0 + bounce * 52.0,
                    base_g + spec_broad * 94.0 + spec_sharp * 222.0 + bounce * 64.0,
                    base_b + spec_broad * 102.0 + spec_sharp * 228.0 + bounce * 82.0,
                )
            } else if is_light_gold {
                // Perceptually matched warm metallic gold on light cream fur (`#FDF7F4`):
                // compensates bright-white AA halo & cool-blue contrast so Gaetteok's Gold bell
                // matches Doknyang's rich warm gold tone instead of appearing bright lemon-yellow.
                let (base_r, base_g, base_b) = if s < 0.55 {
                    let k = s / 0.55;
                    (
                        mix(128.0, 214.0, k),
                        mix(76.0, 156.0, k),
                        mix(10.0, 24.0, k),
                    )
                } else {
                    let k = (s - 0.55) / 0.45;
                    (
                        mix(214.0, 244.0, k),
                        mix(156.0, 196.0, k),
                        mix(24.0, 62.0, k),
                    )
                };
                (
                    base_r + spec_broad * 86.0 + spec_sharp * 202.0 + bounce * 64.0,
                    base_g + spec_broad * 74.0 + spec_sharp * 190.0 + bounce * 48.0,
                    base_b + spec_broad * 40.0 + spec_sharp * 165.0 + bounce * 14.0,
                )
            } else {
                // Rich warm metallic gold ramp: deep bronze -> gleaming classic gold -> sunlit champagne highlight
                let (base_r, base_g, base_b) = if s < 0.55 {
                    let k = s / 0.55;
                    (
                        mix(154.0, 240.0, k),
                        mix(98.0, 186.0, k),
                        mix(16.0, 40.0, k),
                    )
                } else {
                    let k = (s - 0.55) / 0.45;
                    (
                        mix(240.0, 255.0, k),
                        mix(186.0, 224.0, k),
                        mix(40.0, 94.0, k),
                    )
                };
                (
                    base_r + spec_broad * 95.0 + spec_sharp * 215.0 + bounce * 80.0,
                    base_g + spec_broad * 86.0 + spec_sharp * 208.0 + bounce * 62.0,
                    base_b + spec_broad * 52.0 + spec_sharp * 185.0 + bounce * 18.0,
                )
            };

            if is_bell {
                // Exact world-space normal projected onto bell's 3D collar frame `(col_x, neck_up, col_z)`
                let dv = -sny;
                let n_w = v3(snx, -dv * ce_v + snz * se_v, dv * se_v + snz * ce_v);
                let bx = dot(n_w, col_x);
                let by = dot(n_w, neck_up);
                let bz = dot(n_w, col_z);

                // Subtle 3D equatorial groove & raised catchlight lip around the bell's middle
                let groove = 1.0 - smooth((by - 0.02).abs(), 0.03, 0.11);
                let ridge = 1.0 - smooth((by - 0.13).abs(), 0.02, 0.09);
                if is_silver {
                    r = mix(r, 98.0, groove * 0.40) + ridge * 24.0;
                    g = mix(g, 106.0, groove * 0.40) + ridge * 25.0;
                    b = mix(b, 120.0, groove * 0.40) + ridge * 28.0;
                } else if is_light_gold {
                    r = mix(r, 102.0, groove * 0.40) + ridge * 20.0;
                    g = mix(g, 60.0, groove * 0.40) + ridge * 16.0;
                    b = mix(b, 8.0, groove * 0.40) + ridge * 8.0;
                } else {
                    r = mix(r, 128.0, groove * 0.34) + ridge * 24.0;
                    g = mix(g, 78.0, groove * 0.34) + ridge * 20.0;
                    b = mix(b, 12.0, groove * 0.34) + ridge * 10.0;
                }

                // Classic front-lower cat/dog bell keyhole dot + horizontal sound slit (`—●—`)
                if bz > 0.08 {
                    let front_fade = smooth(bz, 0.08, 0.32);
                    let d_hole = bx.hypot(by + 0.36);
                    let hole_m = (1.0 - smooth(d_hole, 0.14, 0.23)) * front_fade;
                    let d_slit = (bx.abs() - 0.44).max(0.0).hypot(by + 0.36);
                    let slit_m = (1.0 - smooth(d_slit, 0.045, 0.11)) * front_fade;
                    let dark_m = hole_m.max(slit_m);
                    if dark_m > 0.002 {
                        let (dr, dg, db) = if is_silver {
                            (44.0, 50.0, 62.0)
                        } else if is_light_gold {
                            (54.0, 30.0, 5.0)
                        } else {
                            (64.0, 36.0, 6.0)
                        };
                        r = mix(r, dr, dark_m * 0.92);
                        g = mix(g, dg, dark_m * 0.92);
                        b = mix(b, db, dark_m * 0.92);
                    }
                }
            }

            // Crisp metallic grazing contour so both Gold and Silver match consistently on dark & bright fur!
            if is_silver {
                let edge_dark = (1.0 - snz).powf(2.0) * 0.64;
                r = mix(r, 80.0, edge_dark).clamp(0.0, 255.0);
                g = mix(g, 88.0, edge_dark).clamp(0.0, 255.0);
                b = mix(b, 104.0, edge_dark).clamp(0.0, 255.0);
            } else if is_light_gold {
                let edge_dark = (1.0 - snz).powf(1.85) * 0.72;
                r = mix(r, 82.0, edge_dark).clamp(0.0, 255.0);
                g = mix(g, 46.0, edge_dark).clamp(0.0, 255.0);
                b = mix(b, 6.0, edge_dark).clamp(0.0, 255.0);
            } else {
                let edge_dark = (1.0 - snz).powf(2.4) * 0.46;
                r = mix(r, 98.0, edge_dark).clamp(0.0, 255.0);
                g = mix(g, 58.0, edge_dark).clamp(0.0, 255.0);
                b = mix(b, 8.0, edge_dark).clamp(0.0, 255.0);
            }
            (r, g, b)
        };

        for py in y0..y1 {
            let pdy = py as f64 + 0.5 - ty;
            let row_off = py * pw * 4;
            for px in x0..x1 {
                let pdx = px as f64 + 0.5 - tx;
                let u = (sy * pdx - kx * pdy) * inv_det;
                let v = (-ky * pdx + sx * pdy) * inv_det;

                let db = (u - q_bell.x).hypot(v - q_bell.y) - r_bell;
                let dc = (u - q_clasp.x).hypot(v - q_clasp.y) - r_clasp;
                if db > aa_rig && dc > aa_rig {
                    continue;
                }

                let occ = self.depth_at(u, v, 0);

                // Composite tiny top clasp stud first (back), then main metallic bell sphere cleanly over it
                let layers = [
                    (dc, q_clasp, r_clasp, false),
                    (db, q_bell, r_bell, true),
                ];
                let idx = row_off + px * 4;
                for (dist_sdf, q_c, rad, is_bell) in layers {
                    if dist_sdf > aa_rig {
                        continue;
                    }
                    let cov = smooth(-dist_sdf, -aa_rig, aa_rig);
                    if cov <= 0.002 {
                        continue;
                    }
                    let mut du = (u - q_c.x) / rad;
                    let mut dv = (v - q_c.y) / rad;
                    let r2 = du * du + dv * dv;
                    let dz = if r2 < 1.0 {
                        (1.0 - r2).sqrt()
                    } else {
                        let inv = 1.0 / r2.sqrt().max(1e-6);
                        du *= inv;
                        dv *= inv;
                        0.0
                    };
                    let surf_z = q_c.depth + dz * rad;
                    let vis = if occ > surf_z + 0.12 {
                        1.0 - smooth(occ - surf_z, 0.12, 1.15)
                    } else {
                        1.0
                    };
                    let a_f = (cov * vis * g_alpha).clamp(0.0, 1.0);
                    if a_f <= 0.002 {
                        continue;
                    }
                    let (r_c, g_c, b_c) = shade_bell(du, -dv, dz, is_bell);
                    let inv = 1.0 - a_f;
                    data[idx] =
                        (r_c * a_f + data[idx] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                    data[idx + 1] =
                        (g_c * a_f + data[idx + 1] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                    data[idx + 2] =
                        (b_c * a_f + data[idx + 2] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                    data[idx + 3] = (a_f * 255.0 + data[idx + 3] as f64 * inv)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    /// Renders Doknyang's exclusive 3D sculpted crimson necktie anchored cleanly at the red collar:
    /// - Exact collar crimson (`prof.collar_hex = 0xC62626`) with studio fabric shading, plump
    ///   rounded knot, horizontal tuck crease, subtle vertical dimple folds under the knot,
    ///   crisp thin white parallel V-chevron line near the pointed bottom tip, and a small white
    ///   `×` cross centered right inside the V.
    /// - True 3D ray-marched SDF hugging the curved chest/belly with subtle dynamic sway, smooth
    ///   sub-pixel AA edges, and pixel-exact 3D Z-buffer occlusion against torso/head/arms/tail.
    fn draw_collar_necktie(
        &self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        prof: &CharacterProfile,
        hat_sway: [f64; 3],
        sticker_col: Option<Rgba>,
        outline_only: bool,
    ) {
        let (center, col_x, neck_up, col_z) = Self::collar_frame(sk);
        let spine_down = nrm(
            sub(sk.pelvis, sk.chest),
            v3(-sk.torso_axes.y.x, -sk.torso_axes.y.y, -sk.torso_axes.y.z),
        );
        let tie_x = nrm(
            add(sk.torso_axes.x, spine_down, -dot(sk.torso_axes.x, spine_down)),
            col_x,
        );
        let mut tie_fwd = nrm(cross(spine_down, tie_x), sk.torso_axes.z);
        if dot(tie_fwd, sk.torso_axes.z) < 0.0 {
            tie_fwd = v3(-tie_fwd.x, -tie_fwd.y, -tie_fwd.z);
        }

        // Anchor compact 60%-scale knot top snugly on the front of the red collar
        let tie_o = add(add(center, col_z, 9.95), neck_up, 0.35);
        let torso_span = vlen(sub(sk.chest, sk.pelvis)).clamp(11.0, 21.0);
        let tie_len = (torso_span * 0.69).clamp(8.5, 12.2);
        let y_knot = tie_len * 0.265;
        let y_blade_top = y_knot - 0.40;
        let y_corner = tie_len * 0.765;
        let w_top_b: f64 = 1.08;
        let w_max: f64 = 3.00;
        let v_h = (tie_len - y_corner).max(0.8);
        let v_el = w_max.hypot(v_h);
        let dw_dy = (w_max - w_top_b) / (y_corner - y_blade_top).max(0.8);
        let inv_side_n = 1.0 / 1.0_f64.hypot(dw_dy);

        // Gentle tip sway scaled proportionally to the compact tie
        let sway_x = (hat_sway[0] * 0.14).clamp(-1.8, 1.8);
        let sway_z = (hat_sway[2] * 0.09).clamp(-0.20, 1.4);

        let local_to_world = |lx: f64, ly: f64, lz: f64| -> Vec3 {
            add(add(add(tie_o, tie_x, lx), spine_down, ly), tie_fwd, lz)
        };

        // Upper-to-mid chest curve for the shorter 60% tie span (hugs the chest smoothly with zero clipping)
        let z_belly_at = |ly: f64, bx: f64| -> f64 {
            let sc = (ly / tie_len).clamp(0.0, 1.0);
            let sw = ((ly / tie_len) - 0.22).clamp(0.0, 1.0);
            let sw2 = sw * sw;
            0.95 * (PI * 0.70 * sc).sin().powf(0.88) + 1.05 * sc + sway_z * sw2 - 0.075 * bx * bx
        };

        if outline_only {
            let Some(sc) = sticker_col else {
                return;
            };
            // Visibility-gated sticker halo: outline only when the tie front is visible (never phantom-bulging in back views)
            let sample_s: [(f64, f64); 5] = [
                (0.12, 1.88),
                (0.36, 1.40),
                (0.58, 2.25),
                (0.765, w_max),
                (0.98, 0.30),
            ];
            let mut any_vis = false;
            let mut left_pts = Vec::with_capacity(sample_s.len() + 2);
            let mut right_pts = Vec::with_capacity(sample_s.len() + 2);
            for &(frac, hw) in &sample_s {
                let ly = frac * tie_len;
                let sw = (frac - 0.22).clamp(0.0, 1.0);
                let cx = sway_x * sw * sw;
                let zc = z_belly_at(ly, 0.0) + if frac < 0.27 { 0.56 } else { 0.24 };
                let qc = project(local_to_world(cx, ly, zc + 0.65));
                let occ = self.depth_at(qc.x, qc.y, 0);
                if occ < -1e8 || qc.depth + 0.95 >= occ - 0.50 {
                    any_vis = true;
                }
                let zl = z_belly_at(ly, -hw) + if frac < 0.27 { 0.38 } else { 0.0 };
                let zr = z_belly_at(ly, hw) + if frac < 0.27 { 0.38 } else { 0.0 };
                left_pts.push(project(local_to_world(cx - hw, ly, zl)));
                right_pts.push(project(local_to_world(cx + hw, ly, zr)));
            }
            if !any_vis {
                return;
            }
            let q_top = project(local_to_world(0.0, 0.0, z_belly_at(0.0, 0.0) + 0.42));
            let q_tip = project(local_to_world(
                sway_x * 0.6084,
                tie_len,
                z_belly_at(tie_len, 0.0) + 0.16,
            ));
            ctx.save();
            ctx.set_fill_style(sc);
            ctx.set_stroke_style(sc);
            ctx.set_round_caps_joins();
            ctx.set_line_width((OUTLINE + 0.65) * 2.0);
            ctx.begin_path();
            ctx.move_to(q_top.x, q_top.y);
            for p in &left_pts {
                ctx.line_to(p.x, p.y);
            }
            ctx.line_to(q_tip.x, q_tip.y);
            for p in right_pts.iter().rev() {
                ctx.line_to(p.x, p.y);
            }
            ctx.close_path();
            ctx.fill();
            ctx.stroke();
            ctx.restore();
            return;
        }

        let [sx, ky, kx, sy, tx, ty] = ctx.current_transform();
        let det = sx * sy - kx * ky;
        if det.abs() <= 1e-8 {
            return;
        }
        let inv_det = 1.0 / det;
        let px_scale = sx.hypot(ky).max(0.1);
        let aa_rig = (0.68 / px_scale).clamp(0.13, 0.78);

        // Tight 3D bounding box projected to screen pixels & camera depth slab
        let lx_lo = -w_max - 1.0 + sway_x.min(0.0);
        let lx_hi = w_max + 1.0 + sway_x.max(0.0);
        let ly_lo = -0.9;
        let ly_hi = tie_len + 0.9;
        let lz_lo = -1.0;
        let lz_hi = 3.2 + sway_z.max(0.0);

        let mut px_min = f64::INFINITY;
        let mut py_min = f64::INFINITY;
        let mut px_max = f64::NEG_INFINITY;
        let mut py_max = f64::NEG_INFINITY;
        let mut d_min = f64::INFINITY;
        let mut d_max = f64::NEG_INFINITY;
        for &cx in &[lx_lo, lx_hi] {
            for &cy in &[ly_lo, ly_hi] {
                for &cz in &[lz_lo, lz_hi] {
                    let q = project(local_to_world(cx, cy, cz));
                    let px = sx * q.x + kx * q.y + tx;
                    let py = ky * q.x + sy * q.y + ty;
                    px_min = px_min.min(px);
                    py_min = py_min.min(py);
                    px_max = px_max.max(px);
                    py_max = py_max.max(py);
                    d_min = d_min.min(q.depth);
                    d_max = d_max.max(q.depth);
                }
            }
        }
        let pw = ctx.width() as usize;
        let ph = ctx.height() as usize;
        let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
        let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
        let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
        let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let (se_v, ce_v) = ELEVATION.sin_cos();
        // Camera forward ray direction `rd = (0, se, ce)` transformed ONCE into tie-local basis
        let rd_w = v3(0.0, se_v, ce_v);
        let ldx = dot(rd_w, tie_x);
        let ldy = dot(rd_w, spine_down);
        let ldz = dot(rd_w, tie_fwd);

        // Extract exact collar crimson RGB (`prof.collar_hex = 0xC62626`)
        let col_r = ((prof.collar_hex >> 16) & 0xFF) as f64;
        let col_g = ((prof.collar_hex >> 8) & 0xFF) as f64;
        let col_b = (prof.collar_hex & 0xFF) as f64;

        // Matching upper-front-left studio key light
        let lx_l = -0.34_f64;
        let ly_l = 0.56_f64;
        let lz_l = 0.755_f64;

        let smax = |a: f64, b: f64, k: f64| -> f64 {
            let h = (k - (a - b).abs()).max(0.0) / k;
            a.max(b) + h * h * k * 0.25
        };
        let smin = |a: f64, b: f64, k: f64| -> f64 {
            let h = (k - (a - b).abs()).max(0.0) / k;
            a.min(b) - h * h * k * 0.25
        };

        // Evaluates `(sdf_all, d_knot, d_blade, inward_v, bx)` in tie-local 3D space
        let eval_tie = |lx: f64, ly: f64, lz: f64| -> (f64, f64, f64, f64, f64) {
            let sw = ((ly / tie_len) - 0.22).clamp(0.0, 1.0);
            let sw2 = sw * sw;
            let bx = lx - sway_x * sw2;
            let ax = bx.abs();
            let zb = z_belly_at(ly, bx);

            // A) Plump rounded collar knot (`ly ∈ [0, y_knot]`)
            let tk = (ly / y_knot).clamp(0.0, 1.0);
            let wk = mix(1.45, 1.04, tk) + (PI * tk.powf(0.82)).sin() * 0.64;
            let dx_k = ax - wk;
            let dy_k = (-ly).max(ly - y_knot);
            let d2_k = dx_k.max(0.0).hypot(dy_k.max(0.0)) + dx_k.max(dy_k).min(0.0);
            let rk = 0.44;
            let dz_k = (lz - (zb + 0.38)).abs() - 0.44;
            let d_knot =
                (d2_k + rk).max(0.0).hypot(dz_k.max(0.0)) + (d2_k + rk).max(dz_k).min(0.0) - rk;

            // B) Flaring tailored blade + pointed bottom V-tip (`ly ∈ [y_blade_top, tie_len]`)
            let ub = ((ly - y_blade_top) / (y_corner - y_blade_top).max(0.8)).clamp(0.0, 1.0);
            let w_side = w_top_b + (w_max - w_top_b) * ub + 0.08 * (PI * ub).sin();
            let d_side = (ax - w_side) * inv_side_n;
            let d_v = ((ax - w_max) * v_h + (ly - y_corner) * w_max) / v_el;
            let d_top = y_blade_top - ly;
            let d2_b = smax(smax(d_side, d_v, 0.14), d_top, 0.12);
            let rb = 0.24;
            let dz_b = (lz - zb).abs() - 0.26;
            let d_blade =
                (d2_b + rb).max(0.0).hypot(dz_b.max(0.0)) + (d2_b + rb).max(dz_b).min(0.0) - rb;

            let d_all = smin(d_knot, d_blade, 0.14);
            (d_all, d_knot, d_blade, -d_v, bx)
        };

        let skip_body_mask = 1u32 << PART_BODY;
        let only_body_skip = !(1u32 << PART_BODY);
        let g_alpha = ctx.global_alpha();
        let data = ctx.pixmap.data_mut();

        for py in y0..y1 {
            let pdy = py as f64 + 0.5 - ty;
            let row_off = py * pw * 4;
            for px in x0..x1 {
                let pdx = px as f64 + 0.5 - tx;
                let u = (sy * pdx - kx * pdy) * inv_det;
                let v = (-ky * pdx + sx * pdy) * inv_det;

                // Pixel's exact 3D camera ray origin at `depth = 0` transformed to tie-local space
                let rel = v3(u - tie_o.x, -v * ce_v - tie_o.y, v * se_v - tie_o.z);
                let lox = dot(rel, tie_x);
                let loy = dot(rel, spine_down);
                let loz = dot(rel, tie_fwd);

                let occ_other = self.depth_at(u, v, skip_body_mask);
                let occ_body = self.depth_at(u, v, only_body_skip);
                let d_stop = d_min.max(occ_other - 1.3).max(occ_body - 1.6);
                if d_max < d_stop {
                    continue;
                }

                // Sphere-trace from camera-front (`d_max`) inward toward `d_stop`
                let mut d = d_max;
                let mut prev_d = d_max;
                let mut min_sdf = f64::INFINITY;
                let mut best_d = d_max;
                let mut hit = false;

                for _ in 0..24 {
                    let lx = lox + ldx * d;
                    let ly = loy + ldy * d;
                    let lz = loz + ldz * d;
                    let (sd, _, _, _, _) = eval_tie(lx, ly, lz);
                    if sd < min_sdf {
                        min_sdf = sd;
                        best_d = d;
                    }
                    if sd <= 0.0 {
                        // Bisect front surface crossing for crisp normals & UV trim
                        let mut lo_b = d;
                        let mut hi_b = prev_d;
                        for _ in 0..4 {
                            let mid = 0.5 * (lo_b + hi_b);
                            let (ms, _, _, _, _) = eval_tie(
                                lox + ldx * mid,
                                loy + ldy * mid,
                                loz + ldz * mid,
                            );
                            if ms <= 0.0 {
                                lo_b = mid;
                            } else {
                                hi_b = mid;
                            }
                        }
                        best_d = 0.5 * (lo_b + hi_b);
                        // Measure interior depth near grazing edges so AA coverage stays C1-continuous
                        for &probe in &[0.45, 1.10, 1.90] {
                            let dp = best_d - probe * aa_rig;
                            let (ps, _, _, _, _) =
                                eval_tie(lox + ldx * dp, loy + ldy * dp, loz + ldz * dp);
                            if ps < min_sdf {
                                min_sdf = ps;
                            }
                        }
                        hit = true;
                        break;
                    }
                    prev_d = d;
                    let step = (sd * 0.85).max(0.28);
                    d -= step;
                    if d < d_stop {
                        break;
                    }
                }

                if !hit && min_sdf > aa_rig {
                    continue;
                }
                let cov = smooth(-min_sdf, -aa_rig, aa_rig);
                if cov <= 0.002 {
                    continue;
                }

                let surf_z = best_d;
                let vis_other = if occ_other > surf_z + 0.10 {
                    1.0 - smooth(occ_other - surf_z, 0.10, 1.05)
                } else {
                    1.0
                };
                let vis_body = if occ_body > surf_z + 0.45 {
                    1.0 - smooth(occ_body - surf_z, 0.45, 1.35)
                } else {
                    1.0
                };
                let a_f = (cov * vis_other.min(vis_body) * g_alpha).clamp(0.0, 1.0);
                if a_f <= 0.002 {
                    continue;
                }

                let lx = lox + ldx * best_d;
                let ly = loy + ldy * best_d;
                let lz = loz + ldz * best_d;
                let (_, d_knot, d_blade, inward_v, bx) = eval_tie(lx, ly, lz);

                // Smooth 3D surface normal via central difference in tie-local space
                let eps = 0.06;
                let gx = eval_tie(lx + eps, ly, lz).0 - eval_tie(lx - eps, ly, lz).0;
                let gy = eval_tie(lx, ly + eps, lz).0 - eval_tie(lx, ly - eps, lz).0;
                let gz = eval_tie(lx, ly, lz + eps).0 - eval_tie(lx, ly, lz - eps).0;
                let gl = (gx * gx + gy * gy + gz * gz).sqrt().max(1e-6);
                let nlx = gx / gl;
                let nly = gy / gl;
                let nlz = gz / gl;

                // World-space normal -> camera-space normal `(snx, sny, snz)`
                let nw = add(
                    add(
                        v3(tie_x.x * nlx, tie_x.y * nlx, tie_x.z * nlx),
                        spine_down,
                        nly,
                    ),
                    tie_fwd,
                    nlz,
                );
                let snx = nw.x;
                let sny = nw.y * ce_v - nw.z * se_v;
                let snz = nw.y * se_v + nw.z * ce_v;

                // Studio fabric shading anchored directly on Doknyang's crimson collar hex (`0xC62626`)
                let ndl = snx * lx_l + sny * ly_l + snz * lz_l;
                let diff = (ndl * 0.54 + 0.52).clamp(0.0, 1.0);
                let shade_k = mix(0.64, 1.08, diff.powf(0.92));
                let mut r = col_r * shade_k;
                let mut g = col_g * shade_k;
                let mut b = col_b * shade_k;

                // Gentle silky sheen along upper-left curve of the knot & center blade
                let sheen = (snx * -0.26 + sny * 0.44 + snz * 0.86)
                    .max(0.0)
                    .powf(5.5)
                    * 0.09;
                r += sheen * 78.0;
                g += sheen * 30.0;
                b += sheen * 30.0;

                // Tucked horizontal crease right where knot meets blade + subtle cloth dimple folds below knot
                let crease_m = 1.0 - smooth((d_knot - d_blade).abs(), 0.03, 0.36);
                let s_norm = (ly / tie_len).clamp(0.0, 1.0);
                let dimple_v = if s_norm > 0.25 && s_norm < 0.56 {
                    let vt = (s_norm - 0.25) / 0.31;
                    let env = (PI * vt).sin().max(0.0);
                    // Two soft shaded folds fanning gently downward from the center knot pinch
                    let spread = 0.38 + vt * 0.44;
                    let fold_l = (-((bx + spread) / 0.36).powi(2)).exp();
                    let fold_r = (-((bx - spread) / 0.36).powi(2)).exp();
                    (fold_l + fold_r).min(1.0) * env * 0.26
                } else {
                    0.0
                };
                let crease_dark = (crease_m * 0.38 + dimple_v).clamp(0.0, 0.54);
                r = mix(r, col_r * 0.36, crease_dark);
                g = mix(g, col_g * 0.28, crease_dark);
                b = mix(b, col_b * 0.32, crease_dark);

                // Crisp white bottom trim (ONLY on front-facing blade surface):
                // 1) Thin crisp white V-chevron line running parallel inside bottom diagonal edges
                // 2) Small crisp white `×` cross centered right inside the V above the corner
                if nlz > 0.20 && d_blade <= d_knot + 0.18 {
                    let front_k = smooth(nlz, 0.20, 0.52);
                    let ax = bx.abs();

                    // White parallel V-chevron line with clear crimson margin below it + subtle outer-corner curve
                    let corner_lift = 0.10 * smooth(ax, w_max * 0.68, w_max);
                    let band_dist = (inward_v - (0.78 + corner_lift)).abs();
                    let in_lower_v = smooth(ly, y_corner - 1.05, y_corner - 0.72);
                    let v_line_m = (1.0 - smooth(band_dist, 0.11, 0.27)) * in_lower_v;

                    // Crisp centered white `×` right inside the white V-chevron
                    let ly_x = tie_len - 2.25;
                    let dy_x = ly - ly_x;
                    let u45 = (bx + dy_x) * FRAC_1_SQRT_2;
                    let v45 = (bx - dy_x) * FRAC_1_SQRT_2;
                    let arm_len = 0.60;
                    let d_seg1 = (u45.abs() - arm_len).max(0.0).hypot(v45);
                    let d_seg2 = (v45.abs() - arm_len).max(0.0).hypot(u45);
                    let d_cross = d_seg1.min(d_seg2);
                    let cross_m = 1.0 - smooth(d_cross, 0.12, 0.27);

                    let trim_m = (v_line_m.max(cross_m) * front_k).clamp(0.0, 1.0);
                    if trim_m > 0.002 {
                        let w_lit = 0.87 + 0.13 * diff;
                        r = mix(r, 252.0 * w_lit, trim_m);
                        g = mix(g, 248.0 * w_lit, trim_m);
                        b = mix(b, 244.0 * w_lit, trim_m);
                    }
                }

                // Crisp deep-crimson grazing rim so the tie edge reads super cleanly over dark fur
                let rim_dark = (1.0 - snz.max(0.0)).powf(2.2) * 0.44;
                r = mix(r, col_r * 0.38, rim_dark).clamp(0.0, 255.0);
                g = mix(g, col_g * 0.28, rim_dark).clamp(0.0, 255.0);
                b = mix(b, col_b * 0.34, rim_dark).clamp(0.0, 255.0);

                let idx = row_off + px * 4;
                let inv = 1.0 - a_f;
                data[idx] = (r * a_f + data[idx] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                data[idx + 1] =
                    (g * a_f + data[idx + 1] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                data[idx + 2] =
                    (b * a_f + data[idx + 2] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                data[idx + 3] = (a_f * 255.0 + data[idx + 3] as f64 * inv)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }

    /// Renders adorable wide 3-lobed plush 3D clay/marshmallow chibi angel wings (`WingStyle::White`)
    /// or sculpted 3D velvet-black bat/devil wings (`WingStyle::Black`) with analytical 3D normal
    /// studio shading and fur-core-gated per-pixel 3D Z-buffer occlusion.
    fn draw_wings(
        &mut self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        pose: &Pose,
        prof: &CharacterProfile,
        wing_style: WingStyle,
        sticker_col: Option<Rgba>,
        pass: WingPass,
    ) {
        if pass == WingPass::Behind || wing_style == WingStyle::None {
            // Pixel-exact 3D Z-buffer occlusion in `WingPass::Front` handles all front/back sorting smoothly!
            return;
        }
        if wing_style == WingStyle::Black {
            self.draw_devil_wings(ctx, sk, pose, prof, sticker_col, pass);
            return;
        }
        let flap = pose.wings.flap;
        let spread = pose.wings.spread.clamp(0.35, 1.45);
        let pitch = pose.wings.pitch;

        // 5 smooth tapered 3D capsules `(u0, v0, r0, u1, v1, r1)` in local wing space:
        // zero beaded sphere bumps, silky-smooth sculpted 3-feather clay-plush angel wing with true 3D thickness!
        const WING_CAPSULES: [(f64, f64, f64, f64, f64, f64); 5] = [
            // 0: Upper inner arch pillow
            (2.2, 0.5, 4.15, 12.8, 2.8, 4.35),
            // 1: Upper outer primary feather sweeping to rounded tip
            (12.8, 2.8, 4.35, 26.6, -2.9, 2.85),
            // 2: Middle cushion feather lobe
            (7.4, -1.6, 4.25, 22.0, -7.8, 2.75),
            // 3: Lower inner feather lobe
            (4.2, -3.7, 3.75, 16.2, -10.8, 2.50),
            // 4: Smooth rounded back-attachment cushion
            (2.2, 0.5, 4.00, 4.2, -3.7, 3.65),
        ];
        const SMIN_K: f64 = 2.6;

        #[derive(Clone, Copy)]
        struct WingCapsule {
            ax: f64,
            ay: f64,
            az: f64,
            ra: f64,
            bx: f64,
            by: f64,
            bz: f64,
            rb: f64,
        }

        struct WingGeom {
            mid_depth: f64,
            caps: [WingCapsule; 5],
            u_min: f64,
            u_max: f64,
            v_min: f64,
            v_max: f64,
        }

        let r_scale = spread.clamp(0.75, 1.25);
        let mut wings: Vec<WingGeom> = Vec::with_capacity(2);
        let (w_rx, w_rz) = if prof.is_chubby {
            (10.2, -14.2)
        } else {
            (6.0, -9.0)
        };
        for side in [1.0_f64, -1.0_f64] {
            // Attach cleanly onto the back surface of the torso with natural backward sweep
            let root = sk.tp(sk.chest, side * w_rx, -4.0, w_rz);
            let out_dir = nrm(
                add(
                    add(
                        v3(
                            sk.torso_axes.x.x * side * 0.94 * flap.cos(),
                            sk.torso_axes.x.y * side * 0.94 * flap.cos(),
                            sk.torso_axes.x.z * side * 0.94 * flap.cos(),
                        ),
                        sk.torso_axes.y,
                        0.68 * flap.sin() - 0.04,
                    ),
                    sk.torso_axes.z,
                    -0.34 - 0.14 * pitch,
                ),
                sk.torso_axes.x,
            );
            let up_dir = nrm(
                add(sk.torso_axes.y, out_dir, -dot(sk.torso_axes.y, out_dir)),
                sk.torso_axes.y,
            );

            let wing_mid = add(root, out_dir, 14.0 * spread);
            let mid_depth = project(wing_mid).depth;

            let mut u_min = f64::INFINITY;
            let mut u_max = f64::NEG_INFINITY;
            let mut v_min = f64::INFINITY;
            let mut v_max = f64::NEG_INFINITY;
            let mut caps = [WingCapsule {
                ax: 0.0,
                ay: 0.0,
                az: 0.0,
                ra: 1.0,
                bx: 0.0,
                by: 0.0,
                bz: 0.0,
                rb: 1.0,
            }; 5];

            for (i, &(u0, v0, r0, u1, v1, r1)) in WING_CAPSULES.iter().enumerate() {
                let qa = project(add(add(root, out_dir, u0 * spread), up_dir, v0 * spread));
                let qb = project(add(add(root, out_dir, u1 * spread), up_dir, v1 * spread));
                let ra = r0 * r_scale;
                let rb = r1 * r_scale;
                caps[i] = WingCapsule {
                    ax: qa.x,
                    ay: qa.y,
                    az: qa.depth,
                    ra,
                    bx: qb.x,
                    by: qb.y,
                    bz: qb.depth,
                    rb,
                };
                u_min = u_min.min(qa.x - ra).min(qb.x - rb);
                u_max = u_max.max(qa.x + ra).max(qb.x + rb);
                v_min = v_min.min(qa.y - ra).min(qb.y - rb);
                v_max = v_max.max(qa.y + ra).max(qb.y + rb);
            }

            wings.push(WingGeom {
                mid_depth,
                caps,
                u_min,
                u_max,
                v_min,
                v_max,
            });
        }

        // Sort both wings strictly back-to-front by 3D depth so nearer wing sits cleanly over farther wing
        wings.sort_by(|a, b| {
            a.mid_depth
                .partial_cmp(&b.mid_depth)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let eval_sdf = |caps: &[WingCapsule; 5], u: f64, v: f64| -> f64 {
            let mut d = 1e9_f64;
            for cp in caps {
                let dx = cp.bx - cp.ax;
                let dy = cp.by - cp.ay;
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 1e-6 {
                    (((u - cp.ax) * dx + (v - cp.ay) * dy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = cp.ax + dx * t;
                let cy = cp.ay + dy * t;
                let rc = cp.ra + (cp.rb - cp.ra) * t;
                let di = (u - cx).hypot(v - cy) - rc;
                if d > 1e8 {
                    d = di;
                } else {
                    let h = (SMIN_K - (di - d).abs()).max(0.0) / SMIN_K;
                    d = di.min(d) - h * h * SMIN_K * 0.25;
                }
            }
            d
        };

        // Silky-smooth C1 front-surface 3D depth `z_front(u, v) = depth_base + dome(-sdf, r_eff)`!
        // Completely free of sphere beading, with natural plush shadow valleys between the 3 feather lobes.
        let eval_front_z = |caps: &[WingCapsule; 5], u: f64, v: f64| -> (f64, f64) {
            let mut d = 1e9_f64;
            let mut ws = 0.0_f64;
            let mut depth_acc = 0.0_f64;
            let mut r_acc = 0.0_f64;
            for cp in caps {
                let dx = cp.bx - cp.ax;
                let dy = cp.by - cp.ay;
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 1e-6 {
                    (((u - cp.ax) * dx + (v - cp.ay) * dy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = cp.ax + dx * t;
                let cy = cp.ay + dy * t;
                let cz = cp.az + (cp.bz - cp.az) * t;
                let rc = cp.ra + (cp.rb - cp.ra) * t;
                let dist = (u - cx).hypot(v - cy);
                let di = dist - rc;
                if d > 1e8 {
                    d = di;
                } else {
                    let h = (SMIN_K - (di - d).abs()).max(0.0) / SMIN_K;
                    d = di.min(d) - h * h * SMIN_K * 0.25;
                }
                let arg = di.max(0.0) * (1.0 / 2.2) + (dist / (rc + 3.0)).powi(2) * 0.45;
                let tx_w = 1.0 + arg * 0.25;
                let tx2 = tx_w * tx_w;
                let w = 1.0 / (tx2 * tx2);
                ws += w;
                depth_acc += w * cz;
                r_acc += w * rc;
            }
            let base_z = if ws > 1e-12 { depth_acc / ws } else { 0.0 };
            let r_eff = if ws > 1e-12 {
                (r_acc / ws).max(2.0)
            } else {
                3.4
            };
            let inside = (-d).max(0.0);
            let h_in = inside.min(r_eff);
            let dome = (h_in * (2.0 * r_eff - h_in)).max(0.0).sqrt();
            (d, base_z + dome)
        };

        for wg in &wings {
            match pass {
                WingPass::Outline => {
                    let Some(sc) = sticker_col else {
                        continue;
                    };
                    // Trace exact smooth sticker outline around the 5-capsule 3D wing metaball SDF!
                    let pad = OUTLINE + 3.0;
                    let gs = 1.0_f64;
                    let gx = wg.u_min - pad;
                    let gy = wg.v_min - pad;
                    let gw = (((wg.u_max - wg.u_min + pad * 2.0) / gs).ceil() as usize + 2).max(4);
                    let gh = (((wg.v_max - wg.v_min + pad * 2.0) / gs).ceil() as usize + 2).max(4);
                    let n_aux = gw * gh;
                    self.aux_field.resize(n_aux, 0.0);
                    for y in 0..gh {
                        let v = gy + y as f64 * gs;
                        let row = y * gw;
                        for x in 0..gw {
                            let u = gx + x as f64 * gs;
                            self.aux_field[row + x] = eval_sdf(&wg.caps, u, v) as f32;
                        }
                    }
                    self.aux_link.resize(n_aux * 2, -1);
                    let loops = Self::trace_buf(
                        &self.aux_field[..n_aux],
                        &mut self.aux_link[..(n_aux * 2)],
                        &mut self.trace_tmp,
                        gw,
                        gh,
                        gx,
                        gy,
                        gs,
                        OUTLINE as f32,
                        4,
                        None,
                    );
                    ctx.save();
                    ctx.set_fill_style(sc);
                    Self::curves(ctx, &loops);
                    ctx.fill();
                    ctx.restore();
                }
                WingPass::Behind => {}
                WingPass::Front => {
                    let [sx, ky, kx, sy, tx, ty] = ctx.current_transform();
                    let det = sx * sy - kx * ky;
                    if det.abs() <= 1e-8 {
                        continue;
                    }
                    let inv_det = 1.0 / det;
                    let px_scale = sx.hypot(ky).max(0.1);
                    let aa_rig = (0.72 / px_scale).clamp(0.18, 0.95);
                    let margin = 1.6;
                    let corners = [
                        (wg.u_min - margin, wg.v_min - margin),
                        (wg.u_max + margin, wg.v_min - margin),
                        (wg.u_max + margin, wg.v_max + margin),
                        (wg.u_min - margin, wg.v_max + margin),
                    ];
                    let mut px_min = f64::INFINITY;
                    let mut py_min = f64::INFINITY;
                    let mut px_max = f64::NEG_INFINITY;
                    let mut py_max = f64::NEG_INFINITY;
                    for (cu, cv) in corners {
                        let px = sx * cu + kx * cv + tx;
                        let py = ky * cu + sy * cv + ty;
                        px_min = px_min.min(px);
                        py_min = py_min.min(py);
                        px_max = px_max.max(px);
                        py_max = py_max.max(py);
                    }
                    let pw = ctx.width() as usize;
                    let ph = ctx.height() as usize;
                    let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
                    let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
                    let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
                    let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;
                    if x0 >= x1 || y0 >= y1 {
                        continue;
                    }

                    // Soft upper-front-left studio key light matching 3D clay turnaround!
                    let lx = -0.34_f64;
                    let ly = 0.56_f64;
                    let lz = 0.755_f64;
                    let eps = 0.42_f64;
                    let g_alpha = ctx.global_alpha();
                    let data = ctx.pixmap.data_mut();

                    for py in y0..y1 {
                        let pdy = py as f64 + 0.5 - ty;
                        let row_off = py * pw * 4;
                        for px in x0..x1 {
                            let pdx = px as f64 + 0.5 - tx;
                            let u = (sy * pdx - kx * pdy) * inv_det;
                            let v = (-ky * pdx + sx * pdy) * inv_det;

                            let (d, wing_z) = eval_front_z(&wg.caps, u, v);
                            if d > aa_rig {
                                continue;
                            }
                            let cov = smooth(-d, -aa_rig, aa_rig);
                            if cov <= 0.002 {
                                continue;
                            }

                            // Pixel-exact 3D Z-buffer test against body/tail, strictly gated inside the
                            // opaque fur core (`sdf < -0.28`) so body/tail sticker outlines NEVER bleed onto wings!
                            let mut vis = 1.0_f64;
                            let fx = (u - self.gx) / self.gs;
                            let fy = (v - self.gy) / self.gs;
                            if fx >= 0.0
                                && fy >= 0.0
                                && fx < (self.gw.saturating_sub(1)) as f64
                                && fy < (self.gh.saturating_sub(1)) as f64
                            {
                                let ix = fx as usize;
                                let iy = fy as usize;
                                let tx_f = fx - ix as f64;
                                let ty_f = fy - iy as f64;
                                let q = iy * self.gw + ix;
                                let s00 = self.sum[q] as f64;
                                let s10 = self.sum[q + 1] as f64;
                                let s01 = self.sum[q + self.gw] as f64;
                                let s11 = self.sum[q + self.gw + 1] as f64;
                                let body_sdf =
                                    mix(mix(s00, s10, tx_f), mix(s01, s11, tx_f), ty_f);
                                let inside_fur = smooth(-body_sdf, 0.25, 0.85);
                                if inside_fur > 0.002 {
                                    let mut occ = self.depth_at(u, v, 0);
                                    if occ < -1e8 {
                                        let mut near_w = -1e9_f64;
                                        for i in 0..self.n {
                                            let x = u - self.cu[i];
                                            let y = v - self.cv[i];
                                            let lim = self.rad[i] + 1.8;
                                            if x * x + y * y <= lim * lim {
                                                let ww =
                                                    self.cw[i] + self.gu[i] * x + self.gv[i] * y;
                                                if ww > near_w {
                                                    near_w = ww;
                                                }
                                            }
                                        }
                                        occ = near_w;
                                    }
                                    if occ > wing_z + 0.10 {
                                        vis = 1.0 - inside_fur * smooth(occ - wing_z, 0.10, 1.25);
                                    }
                                }
                            }
                            let a_f = (cov * vis * g_alpha).clamp(0.0, 1.0);
                            if a_f <= 0.002 {
                                continue;
                            }

                            // Analytical 3D normal from smooth capsule heightfield for silky pillowy clay volume!
                            let (_, z_xp) = eval_front_z(&wg.caps, u + eps, v);
                            let (_, z_xm) = eval_front_z(&wg.caps, u - eps, v);
                            let (_, z_yp) = eval_front_z(&wg.caps, u, v + eps);
                            let (_, z_ym) = eval_front_z(&wg.caps, u, v - eps);
                            let dz_du = (z_xp - z_xm) / (2.0 * eps);
                            let dz_dv = (z_yp - z_ym) / (2.0 * eps);
                            let n_len = (dz_du * dz_du + dz_dv * dz_dv + 1.0).sqrt();
                            let nx = -dz_du / n_len;
                            let ny = dz_dv / n_len;
                            let nz = 1.0 / n_len;

                            // Silky satin-matte clay lighting + gentle marshmallow highlight + delicate grazing rim
                            let ndl = nx * lx + ny * ly + nz * lz;
                            let wrap = (ndl * 0.54 + 0.46).clamp(0.0, 1.0);
                            let shade = wrap.powf(0.86);
                            let hx = -0.185_f64;
                            let hy = 0.305_f64;
                            let hz = 0.934_f64;
                            let spec = (nx * hx + ny * hy + nz * hz).max(0.0).powf(14.0) * 0.12;
                            let edge_rim = (1.0 - nz).powf(2.4) * 0.22;

                            let r_c = (mix(210.0, 255.0, shade) + spec * 255.0 - edge_rim * 38.0)
                                .clamp(0.0, 255.0);
                            let g_c = (mix(219.0, 255.0, shade) + spec * 255.0 - edge_rim * 31.0)
                                .clamp(0.0, 255.0);
                            let b_c = (mix(234.0, 255.0, shade) + spec * 255.0 - edge_rim * 16.0)
                                .clamp(0.0, 255.0);

                            let idx = row_off + px * 4;
                            let sr = r_c * a_f;
                            let sg = g_c * a_f;
                            let sb = b_c * a_f;
                            let inv = 1.0 - a_f;
                            data[idx] =
                                (sr + data[idx] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                            data[idx + 1] =
                                (sg + data[idx + 1] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                            data[idx + 2] =
                                (sb + data[idx + 2] as f64 * inv).round().clamp(0.0, 255.0) as u8;
                            data[idx + 3] = (a_f * 255.0 + data[idx + 3] as f64 * inv)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
    }

    /// Renders sculpted 3D matte-black plush devil/bat wings (`WingStyle::Black`) matching the
    /// arched leading edge, prominent upper thumb peak, 3 pointed lower tips with 2 concave scalloped
    /// membrane arches, and raised internal wing-bone & finger ribs. Uses exact 3D ray-marching +
    /// fur-core-gated 3D Z-buffer occlusion for a single solid sculpted wing at every 360° angle.
    fn draw_devil_wings(
        &mut self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        pose: &Pose,
        prof: &CharacterProfile,
        sticker_col: Option<Rgba>,
        pass: WingPass,
    ) {
        let flap = pose.wings.flap;
        let spread = pose.wings.spread.clamp(0.35, 1.45) * 1.08;
        let inv_spread = 1.0 / spread;
        let pitch = pose.wings.pitch;

        struct DevilWing {
            mid_depth: f64,
            root: Vec3,
            out_dir: Vec3,
            up_dir: Vec3,
            wing_n: Vec3,
            u_min: f64,
            u_max: f64,
            v_min: f64,
            v_max: f64,
            d_min: f64,
            d_max: f64,
        }

        let mut wings: Vec<DevilWing> = Vec::with_capacity(2);
        let (dw_rx, dw_rz) = if prof.is_chubby {
            (10.0, -14.2)
        } else {
            (5.8, -9.0)
        };
        for side in [1.0_f64, -1.0_f64] {
            let root = sk.tp(sk.chest, side * dw_rx, -2.8, dw_rz);
            let out_dir = nrm(
                add(
                    add(
                        v3(
                            sk.torso_axes.x.x * side * 0.94 * flap.cos(),
                            sk.torso_axes.x.y * side * 0.94 * flap.cos(),
                            sk.torso_axes.x.z * side * 0.94 * flap.cos(),
                        ),
                        sk.torso_axes.y,
                        0.68 * flap.sin() - 0.04,
                    ),
                    sk.torso_axes.z,
                    -0.34 - 0.14 * pitch,
                ),
                sk.torso_axes.x,
            );
            let up_dir = nrm(
                add(sk.torso_axes.y, out_dir, -dot(sk.torso_axes.y, out_dir)),
                sk.torso_axes.y,
            );
            let mut wing_n = nrm(cross(out_dir, up_dir), sk.torso_axes.z);
            if dot(wing_n, sk.torso_axes.z) < 0.0 {
                wing_n = v3(-wing_n.x, -wing_n.y, -wing_n.z);
            }
            let mid_depth = project(add(root, out_dir, 14.0 * spread)).depth;

            let mut u_min = f64::INFINITY;
            let mut u_max = f64::NEG_INFINITY;
            let mut v_min = f64::INFINITY;
            let mut v_max = f64::NEG_INFINITY;
            let mut d_min = f64::INFINITY;
            let mut d_max = f64::NEG_INFINITY;
            for &cu in &[-2.8 * spread, 28.8 * spread] {
                for &cv in &[-12.6 * spread, 12.2 * spread] {
                    for &cz in &[-5.6, 3.2] {
                        let p = add(add(add(root, out_dir, cu), up_dir, cv), wing_n, cz);
                        let q = project(p);
                        u_min = u_min.min(q.x);
                        u_max = u_max.max(q.x);
                        v_min = v_min.min(q.y);
                        v_max = v_max.max(q.y);
                        d_min = d_min.min(q.depth);
                        d_max = d_max.max(q.depth);
                    }
                }
            }
            wings.push(DevilWing {
                mid_depth,
                root,
                out_dir,
                up_dir,
                wing_n,
                u_min,
                u_max,
                v_min,
                v_max,
                d_min,
                d_max,
            });
        }

        wings.sort_by(|a, b| {
            a.mid_depth
                .partial_cmp(&b.mid_depth)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let seg_dist = |px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64| -> (f64, f64) {
            let dx = bx - ax;
            let dy = by - ay;
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 1e-6 {
                (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ((px - (ax + dx * t)).hypot(py - (ay + dy * t)), t)
        };

        let smin = |a: f64, b: f64, k: f64| -> f64 {
            let h = (k - (a - b).abs()).max(0.0) / k;
            a.min(b) - h * h * k * 0.25
        };

        // Evaluates `(sdf_3d, bone_ridge, arch_edge)` in local wing space `(wu, wv, wz)`
        let eval_bat = |wu: f64, wv: f64, wz: f64| -> (f64, f64, f64) {
            let u = wu * inv_spread;
            let v = wv * inv_spread;

            // Main bat-wing membrane silhouette: convex upper arch + wrist scoop + 2 concave bottom scallops
            let d_top_arch = (u - 11.8).hypot(v + 5.2) - 15.8;
            let d_left_lo = (4.8 - u) * 0.989 + (2.0 - v) * 0.150;
            let d_bot1 = (u - 6.8) * 0.430 - (v + 11.2) * 0.903;
            let d_bot2 = (u - 15.2) * 0.339 - (v + 7.2) * 0.941;
            let d_scoop = 6.5 - (u - 4.4).hypot(v - 9.4);
            let d_sc1 = 5.45 - (u - 12.23).hypot(v + 11.77);
            let d_sc2 = 7.53 - (u - 22.60).hypot(v + 8.60);
            let d_blade = d_top_arch
                .max(d_left_lo)
                .max(d_bot1.max(d_bot2))
                .max(d_scoop)
                .max(d_sc1)
                .max(d_sc2);

            // Soft rounded attachment stalk entering torso back cleanly
            let (ds_stalk, ts_stalk) = seg_dist(u, v, 0.4, -0.5, 7.6, -0.2);
            let d_stalk = ds_stalk - mix(2.70, 2.95, ts_stalk);
            let d2 = smin(d_blade, d_stalk, 1.45) * spread;

            // Raised wing-arm arch & 2 delicate internal bat finger ribs (matching Attachment 1)
            let mut bone = 0.0_f64;
            let mut arch_hi = 0.0_f64;
            if u > 9.5 && v > -4.2 {
                let d_arch_rim = (14.5 - (u - 11.8).hypot(v + 5.2)).abs();
                let b_top = (1.0 - smooth(d_arch_rim, 0.32, 1.45)) * smooth(u, 9.5, 11.2);
                bone = bone.max(b_top);
                arch_hi = arch_hi.max(1.0 - smooth((15.05 - (u - 11.8).hypot(v + 5.2)).abs(), 0.16, 0.85));
            }
            if u > 1.8 && u < 12.2 && v > -0.5 {
                let d_scoop_rim = (7.45 - (u - 4.4).hypot(v - 9.4)).abs();
                let b_wr = (1.0 - smooth(d_scoop_rim, 0.30, 1.35)) * smooth(v, -0.5, 1.2);
                bone = bone.max(b_wr * 0.92);
                arch_hi = arch_hi.max(
                    (1.0 - smooth((7.15 - (u - 4.4).hypot(v - 9.4)).abs(), 0.16, 0.80))
                        * smooth(v, 0.2, 2.2),
                );
            }
            // Inner finger rib 1 (`P_peak -> P_tip1`) & middle finger rib 2 (`P_peak -> P_tip2`)
            let (dr1a, _) = seg_dist(u, v, 11.2, 9.2, 9.5, -0.6);
            let (dr1b, _) = seg_dist(u, v, 9.5, -0.6, 6.8, -10.8);
            let b_rib1 = 1.0 - smooth(dr1a.min(dr1b), 0.22, 1.05);
            let (dr2a, _) = seg_dist(u, v, 11.2, 9.2, 13.7, 1.2);
            let (dr2b, _) = seg_dist(u, v, 13.7, 1.2, 15.2, -6.8);
            let b_rib2 = 1.0 - smooth(dr2a.min(dr2b), 0.22, 1.05);
            let rib_max = b_rib1.max(b_rib2);
            bone = bone.max(rib_max * 0.86);

            // Subtle second inner parallel accent crease right beneath the top arch (as in Attachment 1)
            let arch_inner = if u > 11.2 && v > -3.5 {
                (1.0 - smooth((12.35 - (u - 11.8).hypot(v + 5.2)).abs(), 0.16, 0.72))
                    * smooth(u, 11.2, 12.8)
            } else {
                0.0
            };
            let ridge_hi = arch_hi.max(arch_inner * 0.70).max(rib_max * 0.72);

            // Gentle backward camber + solid sculpted 3D plush thickness
            let wz_c = -0.0045 * u * u * spread;
            let base_t = mix(1.25, 0.44, (u / 27.5).clamp(0.0, 1.0)) * spread.clamp(0.75, 1.25);
            let half_t = base_t + bone * 0.52;
            let rb = (0.44 * spread.clamp(0.75, 1.20)).min(half_t * 0.92);
            let dz = (wz - wz_c).abs() - (half_t - rb).max(0.05);
            let d3 = (d2 + rb).max(0.0).hypot(dz.max(0.0)) + (d2 + rb).max(dz).min(0.0) - rb;
            (d3, bone, ridge_hi)
        };

        let (se_v, ce_v) = ELEVATION.sin_cos();
        let rd_w = v3(0.0, se_v, ce_v);

        for wg in &wings {
            let ldu = dot(rd_w, wg.out_dir);
            let ldv = dot(rd_w, wg.up_dir);
            let ldz = dot(rd_w, wg.wing_n);

            match pass {
                WingPass::Outline => {
                    let Some(sc) = sticker_col else {
                        continue;
                    };
                    let pad = OUTLINE + 2.8;
                    let gs = 0.85_f64;
                    let gx = wg.u_min - pad;
                    let gy = wg.v_min - pad;
                    let gw = (((wg.u_max - wg.u_min + pad * 2.0) / gs).ceil() as usize + 2).max(4);
                    let gh = (((wg.v_max - wg.v_min + pad * 2.0) / gs).ceil() as usize + 2).max(4);
                    let n_aux = gw * gh;
                    self.aux_field.resize(n_aux, FAR_VAL);

                    for y in 0..gh {
                        let v = gy + y as f64 * gs;
                        let row = y * gw;
                        for x in 0..gw {
                            let u = gx + x as f64 * gs;
                            let rel = v3(u - wg.root.x, -v * ce_v - wg.root.y, v * se_v - wg.root.z);
                            let lou = dot(rel, wg.out_dir);
                            let lov = dot(rel, wg.up_dir);
                            let loz = dot(rel, wg.wing_n);

                            let best_d = if ldz.abs() > 0.28 {
                                // Fast analytical intersection with wing mid-plane (1 step + tiny camber refine)
                                let d0 = (-loz / ldz).clamp(wg.d_min, wg.d_max);
                                let wu0 = lou + ldu * d0;
                                let wz_t = -0.0045 * (wu0 * inv_spread).powi(2) * spread;
                                let d1 = ((wz_t - loz) / ldz).clamp(wg.d_min, wg.d_max);
                                eval_bat(lou + ldu * d1, lov + ldv * d1, loz + ldz * d1).0
                            } else {
                                // Edge-on wing view: sample 7 slices across the thin depth slab
                                let mut m = FAR_VAL as f64;
                                for k in 0..7 {
                                    let d = mix(wg.d_min, wg.d_max, k as f64 / 6.0);
                                    let s = eval_bat(lou + ldu * d, lov + ldv * d, loz + ldz * d).0;
                                    if s < m {
                                        m = s;
                                    }
                                }
                                m
                            };
                            self.aux_field[row + x] = best_d as f32;
                        }
                    }

                    self.aux_link.resize(n_aux * 2, -1);
                    let loops = Self::trace_buf(
                        &self.aux_field[..n_aux],
                        &mut self.aux_link[..(n_aux * 2)],
                        &mut self.trace_tmp,
                        gw,
                        gh,
                        gx,
                        gy,
                        gs,
                        OUTLINE as f32,
                        3,
                        None,
                    );
                    ctx.save();
                    ctx.set_fill_style(sc);
                    Self::curves(ctx, &loops);
                    ctx.fill();
                    ctx.restore();
                }
                WingPass::Behind => {}
                WingPass::Front => {
                    let [sx, ky, kx, sy, tx, ty] = ctx.current_transform();
                    let det = sx * sy - kx * ky;
                    if det.abs() <= 1e-8 {
                        continue;
                    }
                    let inv_det = 1.0 / det;
                    let px_scale = sx.hypot(ky).max(0.1);
                    let aa_rig = (0.70 / px_scale).clamp(0.15, 0.90);
                    let margin = 1.4;
                    let corners = [
                        (wg.u_min - margin, wg.v_min - margin),
                        (wg.u_max + margin, wg.v_min - margin),
                        (wg.u_max + margin, wg.v_max + margin),
                        (wg.u_min - margin, wg.v_max + margin),
                    ];
                    let mut px_min = f64::INFINITY;
                    let mut py_min = f64::INFINITY;
                    let mut px_max = f64::NEG_INFINITY;
                    let mut py_max = f64::NEG_INFINITY;
                    for (cu, cv) in corners {
                        let px = sx * cu + kx * cv + tx;
                        let py = ky * cu + sy * cv + ty;
                        px_min = px_min.min(px);
                        py_min = py_min.min(py);
                        px_max = px_max.max(px);
                        py_max = py_max.max(py);
                    }
                    let pw = ctx.width() as usize;
                    let ph = ctx.height() as usize;
                    let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
                    let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
                    let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
                    let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;
                    if x0 >= x1 || y0 >= y1 {
                        continue;
                    }

                    let lx = -0.34_f64;
                    let ly = 0.56_f64;
                    let lz = 0.755_f64;
                    let hx = -0.185_f64;
                    let hy = 0.305_f64;
                    let hz = 0.934_f64;
                    let g_alpha = ctx.global_alpha();
                    let data = ctx.pixmap.data_mut();

                    for py in y0..y1 {
                        let pdy = py as f64 + 0.5 - ty;
                        let row_off = py * pw * 4;
                        for px in x0..x1 {
                            let pdx = px as f64 + 0.5 - tx;
                            let u = (sy * pdx - kx * pdy) * inv_det;
                            let v = (-ky * pdx + sx * pdy) * inv_det;

                            let rel =
                                v3(u - wg.root.x, -v * ce_v - wg.root.y, v * se_v - wg.root.z);
                            let lou = dot(rel, wg.out_dir);
                            let lov = dot(rel, wg.up_dir);
                            let loz = dot(rel, wg.wing_n);

                            let mut d = wg.d_max;
                            let mut prev_d = wg.d_max;
                            let mut min_sdf = f64::INFINITY;
                            let mut best_d = wg.d_max;
                            let mut hit = false;

                            for _ in 0..24 {
                                let (sd, _, _) =
                                    eval_bat(lou + ldu * d, lov + ldv * d, loz + ldz * d);
                                if sd < min_sdf {
                                    min_sdf = sd;
                                    best_d = d;
                                }
                                if sd <= 0.0 {
                                    let mut lo_b = d;
                                    let mut hi_b = prev_d;
                                    for _ in 0..4 {
                                        let mid = 0.5 * (lo_b + hi_b);
                                        let ms = eval_bat(
                                            lou + ldu * mid,
                                            lov + ldv * mid,
                                            loz + ldz * mid,
                                        )
                                        .0;
                                        if ms <= 0.0 {
                                            lo_b = mid;
                                        } else {
                                            hi_b = mid;
                                        }
                                    }
                                    best_d = 0.5 * (lo_b + hi_b);
                                    for &probe in &[0.45, 1.10, 1.90] {
                                        let dp = best_d - probe * aa_rig;
                                        let ps = eval_bat(
                                            lou + ldu * dp,
                                            lov + ldv * dp,
                                            loz + ldz * dp,
                                        )
                                        .0;
                                        if ps < min_sdf {
                                            min_sdf = ps;
                                        }
                                    }
                                    hit = true;
                                    break;
                                }
                                prev_d = d;
                                d -= (sd * 0.85).max(0.32);
                                if d < wg.d_min {
                                    break;
                                }
                            }

                            if !hit && min_sdf > aa_rig {
                                continue;
                            }
                            let cov = smooth(-min_sdf, -aa_rig, aa_rig);
                            if cov <= 0.002 {
                                continue;
                            }

                            // Pixel-exact 3D Z-buffer test gated inside opaque fur core (`sdf < -0.25`)
                            let wing_z = best_d;
                            let mut vis = 1.0_f64;
                            let fx = (u - self.gx) / self.gs;
                            let fy = (v - self.gy) / self.gs;
                            if fx >= 0.0
                                && fy >= 0.0
                                && fx < (self.gw.saturating_sub(1)) as f64
                                && fy < (self.gh.saturating_sub(1)) as f64
                            {
                                let ix = fx as usize;
                                let iy = fy as usize;
                                let tx_f = fx - ix as f64;
                                let ty_f = fy - iy as f64;
                                let q = iy * self.gw + ix;
                                let s00 = self.sum[q] as f64;
                                let s10 = self.sum[q + 1] as f64;
                                let s01 = self.sum[q + self.gw] as f64;
                                let s11 = self.sum[q + self.gw + 1] as f64;
                                let body_sdf =
                                    mix(mix(s00, s10, tx_f), mix(s01, s11, tx_f), ty_f);
                                let inside_fur = smooth(-body_sdf, 0.25, 0.85);
                                if inside_fur > 0.002 {
                                    let mut occ = self.depth_at(u, v, 0);
                                    if occ < -1e8 {
                                        let mut near_w = -1e9_f64;
                                        for i in 0..self.n {
                                            let x = u - self.cu[i];
                                            let y = v - self.cv[i];
                                            let lim = self.rad[i] + 1.8;
                                            if x * x + y * y <= lim * lim {
                                                let ww =
                                                    self.cw[i] + self.gu[i] * x + self.gv[i] * y;
                                                if ww > near_w {
                                                    near_w = ww;
                                                }
                                            }
                                        }
                                        occ = near_w;
                                    }
                                    if occ > wing_z + 0.10 {
                                        vis = 1.0 - inside_fur * smooth(occ - wing_z, 0.10, 1.25);
                                    }
                                }
                            }
                            let a_f = (cov * vis * g_alpha).clamp(0.0, 1.0);
                            if a_f <= 0.002 {
                                continue;
                            }

                            let wu = lou + ldu * best_d;
                            let wv = lov + ldv * best_d;
                            let wz = loz + ldz * best_d;
                            let (_, bone, ridge_hi) = eval_bat(wu, wv, wz);

                            let eps = 0.09;
                            let gu = eval_bat(wu + eps, wv, wz).0 - eval_bat(wu - eps, wv, wz).0;
                            let gv = eval_bat(wu, wv + eps, wz).0 - eval_bat(wu, wv - eps, wz).0;
                            let gz = eval_bat(wu, wv, wz + eps).0 - eval_bat(wu, wv, wz - eps).0;
                            let gl = (gu * gu + gv * gv + gz * gz).sqrt().max(1e-6);
                            let nw = add(
                                add(
                                    v3(
                                        wg.out_dir.x * (gu / gl),
                                        wg.out_dir.y * (gu / gl),
                                        wg.out_dir.z * (gu / gl),
                                    ),
                                    wg.up_dir,
                                    gv / gl,
                                ),
                                wg.wing_n,
                                gz / gl,
                            );
                            let snx = nw.x;
                            let sny = nw.y * ce_v - nw.z * se_v;
                            let snz = nw.y * se_v + nw.z * ce_v;

                            // Matte-velvet charcoal bat wing with subtle slate-silver ridge highlights
                            let ndl = snx * lx + sny * ly + snz * lz;
                            let wrap = (ndl * 0.54 + 0.46).clamp(0.0, 1.0);
                            let shade = wrap.powf(0.92);
                            let spec = (snx * hx + sny * hy + snz * hz).max(0.0).powf(14.0)
                                * (0.04 + bone * 0.11);
                            let rim = (1.0 - snz.max(0.0)).powf(2.6) * 0.15;

                            let r_c = (mix(12.0, 30.0, shade)
                                + bone * 11.0
                                + ridge_hi * 32.0
                                + spec * 115.0
                                + rim * 36.0)
                                .clamp(0.0, 255.0);
                            let g_c = (mix(13.0, 32.0, shade)
                                + bone * 12.0
                                + ridge_hi * 35.0
                                + spec * 122.0
                                + rim * 40.0)
                                .clamp(0.0, 255.0);
                            let b_c = (mix(17.0, 39.0, shade)
                                + bone * 15.0
                                + ridge_hi * 46.0
                                + spec * 138.0
                                + rim * 52.0)
                                .clamp(0.0, 255.0);

                            let idx = row_off + px * 4;
                            let inv = 1.0 - a_f;
                            data[idx] =
                                (r_c * a_f + data[idx] as f64 * inv).round().clamp(0.0, 255.0)
                                    as u8;
                            data[idx + 1] = (g_c * a_f + data[idx + 1] as f64 * inv)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            data[idx + 2] = (b_c * a_f + data[idx + 2] as f64 * inv)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                            data[idx + 3] = (a_f * 255.0 + data[idx + 3] as f64 * inv)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
    }

    /// Projects a 2D face-surface decal onto the wide-round chibi skull ellipsoid.
    fn face_decal<'a>(
        &'a self,
        sk: &'a Skeleton,
        sd: [f64; 3],
        az: f64,
        el: f64,
    ) -> impl Fn(f64, f64) -> DecalPt + 'a {
        let (sa, ca) = az.sin_cos();
        let (se_a, ce_a) = el.sin_cos();
        let lx = sd[0] * sa * ce_a;
        let ly = sd[1] * se_a;
        let lz = sd[2] * ca * ce_a;
        let nx = lx / (sd[0] * sd[0]);
        let ny = ly / (sd[1] * sd[1]);
        let nz = lz / (sd[2] * sd[2]);
        let nl = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-9);
        let n_loc = v3(nx / nl, ny / nl, nz / nl);
        let up_ref = v3(0.0, 1.0, 0.0);
        let t_x = nrm(cross(up_ref, n_loc), v3(1.0, 0.0, 0.0));
        let t_y = nrm(cross(n_loc, t_x), up_ref);
        let (se_v, ce_v) = ELEVATION.sin_cos();
        let view_dir = v3(0.0, se_v, ce_v);
        let skip_skull = 1u32 << PART_SKULL;

        move |dx: f64, dy: f64| -> DecalPt {
            let px_l = lx + t_x.x * dx + t_y.x * dy;
            let py_l = ly + t_x.y * dx + t_y.y * dy;
            let pz_l = lz + t_x.z * dx + t_y.z * dy;
            let r_s = ((px_l / sd[0]).powi(2) + (py_l / sd[1]).powi(2) + (pz_l / sd[2]).powi(2))
                .sqrt()
                .max(1e-6);
            let sx = px_l / r_s;
            let sy = py_l / r_s;
            let sz = pz_l / r_s;
            let w_pt = sk.hp(sx, sy, sz);
            let wn = nrm_z(v3(
                sk.head_axes.x.x * (sx / (sd[0] * sd[0]))
                    + sk.head_axes.y.x * (sy / (sd[1] * sd[1]))
                    + sk.head_axes.z.x * (sz / (sd[2] * sd[2])),
                sk.head_axes.x.y * (sx / (sd[0] * sd[0]))
                    + sk.head_axes.y.y * (sy / (sd[1] * sd[1]))
                    + sk.head_axes.z.y * (sz / (sd[2] * sd[2])),
                sk.head_axes.x.z * (sx / (sd[0] * sd[0]))
                    + sk.head_axes.y.z * (sy / (sd[1] * sd[1]))
                    + sk.head_axes.z.z * (sz / (sd[2] * sd[2])),
            ));
            let f_vis = dot(wn, view_dir);
            let q = project(w_pt);
            let occ = self.depth_at(q.x, q.y, skip_skull);
            let ok = f_vis > 0.04 && (occ < q.depth + 2.0);
            DecalPt {
                u: q.x,
                v: q.y,
                f: f_vis,
                ok,
            }
        }
    }

    fn draw_face(
        &self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        pose: &Pose,
        prof: &CharacterProfile,
        accessory: Accessory,
    ) {
        let sd = prof.skull_dim;
        let e = pose.eyes;
        let open = e.open.clamp(0.0, 1.3);
        let hap = e.happy.clamp(0.0, 1.0);
        let diz = e.dizzy.clamp(0.0, 1.0);
        let squint = e.squint.clamp(0.0, 1.0);
        let look_x = e.look_x.clamp(-1.0, 1.0);
        let look_y = e.look_y.clamp(-1.0, 1.0);

        let al0 = ctx.global_alpha();
        ctx.set_round_caps_joins();

        // Wide-set adorable chibi eyes (low chibi height on 뚱떡이 so eyes & glasses sit cozily close to the mouth!)
        let eye_az = if prof.is_chubby { 0.43 } else { 0.44 };
        let eye_el = if prof.is_chubby { -0.06 } else { -0.04 };
        let eye_r = if prof.is_chubby { 3.45 } else { 3.75 };

        for side in [1.0_f64, -1.0_f64] {
            let d_fn = self.face_decal(
                sk,
                sd,
                side * eye_az + look_x * 0.12,
                eye_el + look_y * 0.10,
            );
            let c = d_fn(0.0, 0.0);
            if !c.ok {
                continue;
            }
            let vis = smooth(c.f, 0.05, 0.24);
            ctx.set_global_alpha(al0 * vis);

            if diz > 0.3 {
                // Crisp thinner counter-rotating dizzy spiral eyes for Shake Hardly (CatCursor-inspired)
                let col = if prof.is_light {
                    Rgba::from_hex(0x231E1C)
                } else {
                    Rgba::from_hex(prof.mouth_line_hex)
                };
                ctx.set_stroke_style(col);
                ctx.set_line_width(0.95);
                let r_max = eye_r * 1.30;
                ctx.begin_path();
                let mut started = false;
                for i in 0..=44 {
                    let u = i as f64 / 44.0;
                    let ang = u * TAU * 1.75 - e.phase;
                    let rad = r_max * (0.10 + 0.90 * u);
                    let q = d_fn(ang.cos() * rad * side, ang.sin() * rad);
                    if q.ok {
                        if started {
                            ctx.line_to(q.u, q.v);
                        } else {
                            ctx.move_to(q.u, q.v);
                            started = true;
                        }
                    }
                }
                ctx.stroke();
            } else if squint > 0.35 {
                // Scrunched / wincing chevron eyes (`>_<`) — left eye `>`, right eye `<` pointing inward toward nose!
                ctx.set_stroke_style(Rgba::from_hex(prof.lid_hex));
                ctx.set_line_width(2.25);
                let p_top = d_fn(side * eye_r * 0.94, eye_r * 0.80);
                let p_mid = d_fn(-side * eye_r * 0.72, 0.0);
                let p_bot = d_fn(side * eye_r * 0.94, -eye_r * 0.80);
                if p_top.ok && p_mid.ok && p_bot.ok {
                    ctx.begin_path();
                    ctx.move_to(p_top.u, p_top.v);
                    ctx.line_to(p_mid.u, p_mid.v);
                    ctx.line_to(p_bot.u, p_bot.v);
                    ctx.stroke();
                }
            } else if hap > 0.45 {
                // Happy smiling arcs (^ ^)
                ctx.set_stroke_style(Rgba::from_hex(prof.lid_hex));
                ctx.set_line_width(2.2);
                ctx.begin_path();
                let mut started = false;
                for i in 0..=12 {
                    let u = i as f64 / 12.0;
                    let a = PI * u;
                    let q = d_fn(-a.cos() * eye_r * 1.15, a.sin() * eye_r * 0.85 - 1.0);
                    if q.ok {
                        if started {
                            ctx.line_to(q.u, q.v);
                        } else {
                            ctx.move_to(q.u, q.v);
                            started = true;
                        }
                    }
                }
                ctx.stroke();
            } else if open < 0.22 {
                // Peaceful closed sleeping/blinking eye line
                ctx.set_stroke_style(Rgba::from_hex(prof.lid_hex));
                ctx.set_line_width(2.0);
                ctx.begin_path();
                let mut started = false;
                for i in 0..=10 {
                    let u = (i as f64 / 10.0) * 2.0 - 1.0;
                    let q = d_fn(u * eye_r * 1.05, -0.5 + (1.0 - u * u) * -0.7);
                    if q.ok {
                        if started {
                            ctx.line_to(q.u, q.v);
                        } else {
                            ctx.move_to(q.u, q.v);
                            started = true;
                        }
                    }
                }
                ctx.stroke();
            } else {
                // Open round bead eye (with subtle glossy shine on Doknyang's black face!)
                let ry_k = open.clamp(0.25, 1.15);
                let mut pts = Vec::with_capacity(20);
                for i in 0..20 {
                    let a = (i as f64 / 20.0) * TAU;
                    let q = d_fn(a.cos() * eye_r, a.sin() * eye_r * ry_k);
                    if q.ok {
                        pts.push(q);
                    }
                }
                if pts.len() >= 6 {
                    ctx.begin_path();
                    for (i, q) in pts.iter().enumerate() {
                        if i == 0 {
                            ctx.move_to(q.u, q.v);
                        } else {
                            ctx.line_to(q.u, q.v);
                        }
                    }
                    ctx.close_path();
                    ctx.set_fill_style(Rgba::from_hex(prof.eye_fill_hex));
                    ctx.fill();
                    if let Some(ring_hex) = prof.eye_ring_hex {
                        ctx.set_stroke_style(Rgba::from_hex(ring_hex));
                        ctx.set_line_width(1.1);
                        ctx.stroke();
                    }
                    if prof.eye_shine {
                        let sh = d_fn(-eye_r * 0.32, eye_r * 0.34 * ry_k);
                        if sh.ok {
                            ctx.begin_path();
                            ctx.arc(sh.u, sh.v, (1.15 * sh.f).clamp(0.65, 1.35), 0.0, TAU);
                            ctx.set_fill_style(Rgba::rgba(255, 255, 255, 0.88));
                            ctx.fill();
                        }
                    }
                }
            }
        }
        ctx.set_global_alpha(al0);

        // Mouth: `:D` wide grinning open mouth, O-mouth (yawn/shout), or character default (`—` / `:3`)!
        let mouth_el = if prof.is_chubby { -0.36 } else { -0.26 };
        let m_fn = self.face_decal(sk, sd, look_x * 0.06, mouth_el + look_y * 0.05);
        let mc = m_fn(0.0, 0.0);
        if mc.ok {
            let vis = smooth(mc.f, 0.06, 0.25);
            ctx.set_global_alpha(al0 * vis);
            let mo = pose.mouth.open.clamp(0.0, 1.2);
            let mg = pose.mouth.grin.clamp(0.0, 1.2);
            if mg > 0.15 {
                // Wide happy smiling open `:D` mouth (flat cheerful upper curve + rounded D lower opening + pink tongue!)
                let k = mg.min(1.0);
                let mw = mix(3.8, 6.2, k);
                let mh = mix(2.6, 5.8, k);
                let top_y = 1.6;
                let mut dpts = Vec::with_capacity(24);
                // Top gently smiling lip from left to right
                for i in 0..=8 {
                    let u = i as f64 / 8.0;
                    let x = mix(-mw, mw, u);
                    let y = top_y + (u - 0.5).powi(2) * 1.4;
                    let q = m_fn(x, y);
                    if q.ok {
                        dpts.push(q);
                    }
                }
                // Lower D-curve from right back to left
                for i in 1..=14 {
                    let a = (i as f64 / 15.0) * PI;
                    let x = a.cos() * mw;
                    let y = top_y - a.sin() * mh;
                    let q = m_fn(x, y);
                    if q.ok {
                        dpts.push(q);
                    }
                }
                if dpts.len() >= 6 {
                    ctx.begin_path();
                    for (i, q) in dpts.iter().enumerate() {
                        if i == 0 {
                            ctx.move_to(q.u, q.v);
                        } else {
                            ctx.line_to(q.u, q.v);
                        }
                    }
                    ctx.close_path();
                    let fill_col = if prof.is_light {
                        Rgba::from_hex(0x6B2732)
                    } else {
                        Rgba::from_hex(0xB8364A)
                    };
                    ctx.set_fill_style(fill_col);
                    ctx.fill();
                    // Cute bright pink tongue nestled inside lower half of `:D`
                    let mut tpts = Vec::with_capacity(14);
                    for i in 0..14 {
                        let a = (i as f64 / 14.0) * TAU;
                        let q = m_fn(a.cos() * mw * 0.58, top_y - mh * 0.66 + a.sin() * mh * 0.30);
                        if q.ok {
                            tpts.push(q);
                        }
                    }
                    if tpts.len() >= 4 {
                        ctx.begin_path();
                        for (i, q) in tpts.iter().enumerate() {
                            if i == 0 {
                                ctx.move_to(q.u, q.v);
                            } else {
                                ctx.line_to(q.u, q.v);
                            }
                        }
                        ctx.close_path();
                        ctx.set_fill_style(Rgba::from_hex(if prof.is_light {
                            0xFF8C98
                        } else {
                            0xFFA2B4
                        }));
                        ctx.fill();
                    }
                    // Crisp upper lip & outer edge contour so `:D` pops clearly on both dark and light faces
                    ctx.set_stroke_style(Rgba::from_hex(if prof.is_light {
                        0x261B1A
                    } else {
                        0xE2E4EE
                    }));
                    ctx.set_line_width(1.35);
                    ctx.begin_path();
                    for (i, q) in dpts.iter().enumerate() {
                        if i == 0 {
                            ctx.move_to(q.u, q.v);
                        } else {
                            ctx.line_to(q.u, q.v);
                        }
                    }
                    ctx.close_path();
                    ctx.stroke();
                }
            } else if mo > 0.06 {
                // Cute open mouth (yawn / meow / surprise)
                let mw = mix(2.2, 5.2, mo.min(1.0));
                let mh = mix(1.8, 6.2, mo.min(1.0));
                let mut mpts = Vec::with_capacity(18);
                for i in 0..18 {
                    let a = (i as f64 / 18.0) * TAU;
                    let q = m_fn(a.cos() * mw, a.sin() * mh - 0.5);
                    if q.ok {
                        mpts.push(q);
                    }
                }
                if mpts.len() >= 5 {
                    ctx.begin_path();
                    for (i, q) in mpts.iter().enumerate() {
                        if i == 0 {
                            ctx.move_to(q.u, q.v);
                        } else {
                            ctx.line_to(q.u, q.v);
                        }
                    }
                    ctx.close_path();
                    ctx.set_fill_style(Rgba::from_hex(prof.mouth_open_hex));
                    ctx.fill();
                    // Pink tongue
                    let mut tpts = Vec::with_capacity(14);
                    for i in 0..14 {
                        let a = (i as f64 / 14.0) * TAU;
                        let q = m_fn(a.cos() * mw * 0.58, a.sin() * mh * 0.42 - mh * 0.48);
                        if q.ok {
                            tpts.push(q);
                        }
                    }
                    if tpts.len() >= 4 {
                        ctx.begin_path();
                        for (i, q) in tpts.iter().enumerate() {
                            if i == 0 {
                                ctx.move_to(q.u, q.v);
                            } else {
                                ctx.line_to(q.u, q.v);
                            }
                        }
                        ctx.close_path();
                        ctx.set_fill_style(Rgba::from_hex(0xF2878C));
                        ctx.fill();
                    }
                }
            } else {
                ctx.set_stroke_style(Rgba::from_hex(prof.mouth_line_hex));
                match prof.mouth_style {
                    MouthStyle::FlatBar => {
                        // Signature Gaetteok straight horizontal dash `—` (slightly wider & sleeker on Chubby Gaetteok!)
                        let (mw, lw) = if prof.is_chubby { (5.8, 1.85) } else { (4.3, 2.2) };
                        ctx.set_line_width(lw);
                        let p0 = m_fn(-mw, 0.0);
                        let p1 = m_fn(mw, 0.0);
                        if p0.ok && p1.ok {
                            ctx.begin_path();
                            ctx.move_to(p0.u, p0.v);
                            ctx.line_to(p1.u, p1.v);
                            ctx.stroke();
                        }
                    }
                    MouthStyle::CatW => {
                        // Signature Doknyang cute `:3` (`w`) mouth
                        ctx.set_line_width(1.65);
                        ctx.begin_path();
                        let mut started = false;
                        for i in 0..=16 {
                            let u = i as f64 / 16.0;
                            let x = (u * 2.0 - 1.0) * 4.4;
                            let lobe = if u < 0.5 {
                                let k = u * 2.0;
                                -(k * PI).sin() * 1.9
                            } else {
                                let k = (u - 0.5) * 2.0;
                                -(k * PI).sin() * 1.9
                            };
                            let q = m_fn(x, lobe + 0.6);
                            if q.ok {
                                if started {
                                    ctx.line_to(q.u, q.v);
                                } else {
                                    ctx.move_to(q.u, q.v);
                                    started = true;
                                }
                            }
                        }
                        ctx.stroke();
                    }
                }
            }
            ctx.set_global_alpha(al0);
        }

        // Chubby Gaetteok signature double-chin crease (`︶`) + crooked hand-drawn wire glasses!
        if prof.is_chubby {
            let (se_v, ce_v) = ELEVATION.sin_cos();
            let view_dir = v3(0.0, se_v, ce_v);
            let skip_skull = 1u32 << PART_SKULL;
            let to_world_dir = |v: Vec3| -> Vec3 {
                nrm_z(v3(
                    sk.head_axes.x.x * v.x + sk.head_axes.y.x * v.y + sk.head_axes.z.x * v.z,
                    sk.head_axes.x.y * v.x + sk.head_axes.y.y * v.y + sk.head_axes.z.y * v.z,
                    sk.head_axes.x.z * v.x + sk.head_axes.y.z * v.y + sk.head_axes.z.z * v.z,
                ))
            };

            // 1) Delicate, subtle double-chin fold line projected low on the trimmer overhanging chin sphere
            let mut chin_pts: Vec<ProjPt> = Vec::with_capacity(25);
            let mut chin_vis: f64 = 0.0;
            for i in 0..=24 {
                let t = (i as f64 / 24.0) * 2.0 - 1.0;
                let lx = t * 10.8 - 0.2;
                let ly = -16.8 + t * t * 3.8;
                let dy_c = ly + 12.2;
                let rem = (1.0 - (lx / 15.0).powi(2) - (dy_c / 9.6).powi(2)).max(0.02);
                let lz = 4.3 + 13.8 * rem.sqrt();
                let n_loc = nrm(
                    v3(
                        lx / (15.0 * 15.0),
                        dy_c / (9.6 * 9.6),
                        (lz - 4.3) / (13.8 * 13.8),
                    ),
                    v3(0.0, 0.0, 1.0),
                );
                let wn = to_world_dir(n_loc);
                let fv = dot(wn, view_dir);
                let q = project(sk.hp(lx, ly, lz));
                let occ = self.depth_at(q.x, q.y, skip_skull);
                if fv > 0.04 && occ < q.depth + 1.8 {
                    chin_pts.push(q);
                    chin_vis = chin_vis.max(fv);
                }
            }
            if chin_pts.len() >= 4 {
                let vis = smooth(chin_vis, 0.04, 0.22);
                // Very soft warm shading rim under the double-chin fold
                ctx.set_global_alpha(al0 * vis * 0.22);
                ctx.set_stroke_style(Rgba::from_hex(prof.rim_hex));
                ctx.set_line_width(1.9);
                ctx.begin_path();
                ctx.move_to(chin_pts[0].x, chin_pts[0].y + 0.9);
                for p in &chin_pts[1..] {
                    ctx.line_to(p.x, p.y + 0.9);
                }
                ctx.stroke();

                // Soft, pale warm-taupe double-chin contour line
                ctx.set_global_alpha(al0 * vis * 0.38);
                ctx.set_stroke_style(Rgba::from_hex(0xACA098));
                ctx.set_line_width(0.98);
                ctx.begin_path();
                ctx.move_to(chin_pts[0].x, chin_pts[0].y);
                for p in &chin_pts[1..] {
                    ctx.line_to(p.x, p.y);
                }
                ctx.stroke();
            }

            // 2) Crooked hand-drawn wire glasses (`삐뚤빼뚤한 선 안경`) in true 3D around the skull!
            let proj_glass = |lx: f64, ly: f64, lz_hint: Option<f64>, lift: f64, f_min: f64| -> Option<ProjPt> {
                let (sx, sy, sz) = if let Some(lz) = lz_hint {
                    let r_s = ((lx / sd[0]).powi(2) + (ly / sd[1]).powi(2) + (lz / sd[2]).powi(2))
                        .sqrt()
                        .max(1e-6);
                    (lx / r_s, ly / r_s, lz / r_s)
                } else {
                    let rem = (1.0 - (lx / sd[0]).powi(2) - (ly / sd[1]).powi(2)).max(0.01);
                    (lx, ly, sd[2] * rem.sqrt())
                };
                let n_loc = nrm(
                    v3(
                        sx / (sd[0] * sd[0]),
                        sy / (sd[1] * sd[1]),
                        sz / (sd[2] * sd[2]),
                    ),
                    v3(0.0, 0.0, 1.0),
                );
                let wn = to_world_dir(n_loc);
                let fv = dot(wn, view_dir);
                if fv < f_min {
                    return None;
                }
                let p_out = add(sk.hp(sx, sy, sz), wn, lift);
                let q = project(p_out);
                let occ = self.depth_at(q.x, q.y, 0);
                if occ > q.depth + 1.15 {
                    return None;
                }
                Some(q)
            };

            let stroke_poly_3d = |ctx: &mut Canvas2d, pts: &[Option<ProjPt>], closed: bool| {
                let n = pts.len();
                if n < 2 {
                    return;
                }
                ctx.begin_path();
                let mut open = false;
                let total = if closed { n + 1 } else { n };
                for idx in 0..total {
                    if let Some(q) = pts[idx % n] {
                        if !open {
                            ctx.move_to(q.x, q.y);
                            open = true;
                        } else {
                            ctx.line_to(q.x, q.y);
                        }
                    } else if open {
                        ctx.stroke();
                        ctx.begin_path();
                        open = false;
                    }
                }
                if open {
                    ctx.stroke();
                }
            };

            let build_wobbly_lens = |cx: f64,
                                     cy: f64,
                                     rx: f64,
                                     ry: f64,
                                     tilt: f64,
                                     phase: f64|
             -> Vec<Option<ProjPt>> {
                const N_LENS: usize = 30;
                let (st, ct) = tilt.sin_cos();
                let mut out = Vec::with_capacity(N_LENS);
                for i in 0..N_LENS {
                    let a = (i as f64 / N_LENS as f64) * TAU;
                    let ca = a.cos();
                    let sa = a.sin();
                    // Generous hand-drawn rounded-rectangle squircle with unmistakable wobbly crookedness
                    let bx = ca.signum() * ca.abs().powf(0.58);
                    let by = sa.signum() * sa.abs().powf(0.58);
                    let wx = rx
                        * (1.0
                            + 0.072 * (2.0 * a + phase).sin()
                            - 0.052 * (3.0 * a - phase).cos()
                            + 0.032 * (5.0 * a + phase).sin());
                    let wy = ry
                        * (1.0
                            - 0.064 * (2.0 * a - phase * 0.7).cos()
                            + 0.054 * (3.0 * a + phase).sin()
                            - 0.028 * (4.0 * a - phase).cos());
                    let ux = bx * wx;
                    let uy = by * wy;
                    let lx = cx + ux * ct - uy * st;
                    let ly = cy + ux * st + uy * ct;
                    out.push(proj_glass(lx, ly, None, 1.25, -0.02));
                }
                out
            };

            // Viewer-left lens (`x < 0`): lowered snugly around low chibi eyes right above/along the mouth
            let left_lens = build_wobbly_lens(-9.6, -0.55, 6.2, 5.25, 0.11, 0.65);
            // Viewer-right lens (`x > 0`): slightly lower, wider & tilted slightly clockwise (matching sketch!)
            let right_lens = build_wobbly_lens(9.4, -1.65, 6.85, 4.85, -0.07, 2.15);

            // Slightly crooked nose bridge connecting the two uneven lenses
            let mut bridge_pts: Vec<Option<ProjPt>> = Vec::with_capacity(7);
            for i in 0..=6 {
                let u = i as f64 / 6.0;
                let lx = mix(-3.35, 2.55, u);
                let ly = mix(-0.65, -1.45, u) - (u * PI).sin() * 0.28;
                bridge_pts.push(proj_glass(lx, ly, None, 1.30, -0.02));
            }

            // Straight horizontal temple arms (gently pre-sloped to compensate 22° camera elevation!)
            let mut arm_l_pts: Vec<Option<ProjPt>> = Vec::with_capacity(9);
            let mut arm_r_pts: Vec<Option<ProjPt>> = Vec::with_capacity(9);
            for i in 0..=8 {
                let u = i as f64 / 8.0;
                // Viewer-left arm (`x < 0`): straight back from upper-outer left lens to left ear base
                let az_l = mix(-0.77, -1.52, u);
                let lx_l = sd[0] * az_l.sin();
                let lz_l = sd[2] * az_l.cos();
                let ly_l = mix(0.75, -1.15, u) + (u * PI).sin() * 0.18;
                arm_l_pts.push(proj_glass(lx_l, ly_l, Some(lz_l), 1.20, -0.14));

                // Viewer-right arm (`x > 0`): straight back from upper-outer right lens to right ear base
                let az_r = mix(0.79, 1.52, u);
                let lx_r = sd[0] * az_r.sin();
                let lz_r = sd[2] * az_r.cos();
                let ly_r = mix(-0.45, -1.75, u) - (u * PI).sin() * 0.16;
                arm_r_pts.push(proj_glass(lx_r, ly_r, Some(lz_r), 1.20, -0.14));
            }

            ctx.set_global_alpha(al0);
            ctx.set_stroke_style(Rgba::from_hex(0x1B1816));
            ctx.set_round_caps_joins();
            ctx.set_line_width(1.28);
            stroke_poly_3d(ctx, &left_lens, true);
            stroke_poly_3d(ctx, &right_lens, true);
            ctx.set_line_width(1.18);
            stroke_poly_3d(ctx, &bridge_pts, false);
            stroke_poly_3d(ctx, &arm_l_pts, false);
            stroke_poly_3d(ctx, &arm_r_pts, false);
        }

        // Forehead loading spinner
        let sp = pose.spinner;
        let al = sp.alpha.clamp(0.0, 1.0);
        if al > 0.02 {
            let spin_el = if matches!(accessory, Accessory::SantaHat) {
                0.35
            } else {
                0.52
            };
            let s_fn = self.face_decal(sk, sd, 0.0, spin_el);
            let lead = sp.phase.rem_euclid(1.0);
            for k in 0..8 {
                let a = (k as f64 / 8.0) * TAU;
                let p0 = s_fn(a.cos() * 3.2, a.sin() * 3.2);
                let p1 = s_fn(a.cos() * 6.0, a.sin() * 6.0);
                if !p0.ok || !p1.ok {
                    continue;
                }
                let age = (lead - k as f64 / 8.0).rem_euclid(1.0);
                let g1 = smooth(age, 0.12, 0.98);
                let rgb = [
                    mix(prof.spin[0][0] as f64, prof.spin[1][0] as f64, g1).round() as u8,
                    mix(prof.spin[0][1] as f64, prof.spin[1][1] as f64, g1).round() as u8,
                    mix(prof.spin[0][2] as f64, prof.spin[1][2] as f64, g1).round() as u8,
                ];
                ctx.set_stroke_style(Rgba::rgba(rgb[0], rgb[1], rgb[2], (al * smooth(p0.f, 0.1, 0.4)) as f32));
                ctx.set_line_width(1.9);
                ctx.begin_path();
                ctx.move_to(p0.u, p0.v);
                ctx.line_to(p1.u, p1.v);
                ctx.stroke();
            }
        }
    }

    /// Returns `(inside_fur, body_depth)` at rig point `(u, v)`.
    /// Evaluates every body part whose melted SDF (`self.field[p]`) covers `(u, v)` so a foreground
    /// part's smooth metaball fillet (e.g., an ear/arm/head edge in front of a far ear/head) can
    /// NEVER fall through to a farther part behind it!
    fn body_occlusion_at(&self, u: f64, v: f64) -> (f64, f64) {
        let fx = (u - self.gx) / self.gs;
        let fy = (v - self.gy) / self.gs;
        if fx < 0.0
            || fy < 0.0
            || fx >= (self.gw.saturating_sub(1)) as f64
            || fy >= (self.gh.saturating_sub(1)) as f64
        {
            return (0.0, -1e9);
        }
        let ix = fx as usize;
        let iy = fy as usize;
        let tx_f = fx - ix as f64;
        let ty_f = fy - iy as f64;
        let q = iy * self.gw + ix;
        let sample = |buf: &[f32]| -> f64 {
            let s00 = buf[q] as f64;
            let s10 = buf[q + 1] as f64;
            let s01 = buf[q + self.gw] as f64;
            let s11 = buf[q + self.gw + 1] as f64;
            mix(mix(s00, s10, tx_f), mix(s01, s11, tx_f), ty_f)
        };
        let body_sdf = sample(&self.sum);
        let inside_fur = smooth(-body_sdf, -0.55, 0.05);
        if inside_fur <= 0.002 {
            return (0.0, -1e9);
        }
        let mut occ = self.depth_at(u, v, 0);
        let mut active_parts = 0u32;
        for p in 0..9 {
            if sample(&self.field[p]) <= 0.55 {
                active_parts |= 1u32 << p;
            }
        }
        if active_parts != 0 {
            for i in 0..self.n {
                if (active_parts & (1u32 << self.part[i])) == 0 {
                    continue;
                }
                let x = u - self.cu[i];
                let y = v - self.cv[i];
                let lim = self.rad[i] + 2.6;
                if x * x + y * y <= lim * lim {
                    let ww = self.cw[i] + self.gu[i] * x + self.gv[i] * y;
                    if ww > occ {
                        occ = ww;
                    }
                }
            }
        }
        (inside_fur, occ)
    }

    fn draw_accessory(
        &mut self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        prof: &CharacterProfile,
        acc: Accessory,
        sway_local: [f64; 3],
        sticker_col: Option<Rgba>,
        pass: AccPass,
    ) {
        if acc == Accessory::None {
            return;
        }
        let is_tall_ears = prof.ear_kind == EarKind::TallFoldedCat;
        let top_y = prof.skull_dim[1]
            - if acc == Accessory::SantaHat {
                if is_tall_ears { 2.4 } else { 3.2 }
            } else {
                0.6
            };
        let hp = |x: f64, y: f64, z: f64| sk.hp(x, top_y + y, z);
        let sway_w = v3(
            sk.head_axes.x.x * sway_local[0] + sk.head_axes.y.x * sway_local[1],
            sk.head_axes.x.y * sway_local[0] + sk.head_axes.y.y * sway_local[1],
            sk.head_axes.x.z * sway_local[0] + sk.head_axes.y.z * sway_local[1],
        );
        let (se_v, ce_v) = ELEVATION.sin_cos();
        let crown_facing = sk.head_axes.y.y * se_v + sk.head_axes.y.z * ce_v;

        ctx.save();
        ctx.set_round_caps_joins();
        match acc {
            Accessory::None => {}
            Accessory::LeafSprout => {
                if pass == AccPass::BehindHead {
                    ctx.restore();
                    return;
                }
                // True 3D volumetric LeafSprout: 5-segment curved 3D stem + two 3-capsule sculpted 3D leaves
                // with exact SDF sticker outline (zero leaf breakthrough!) and per-pixel 3D Z-buffer
                // occlusion against ALL 9 body parts including metaball fillets (zero body/ear clipping!).
                #[derive(Clone, Copy)]
                struct SproutCap {
                    ax: f64,
                    ay: f64,
                    az: f64,
                    ra: f64,
                    bx: f64,
                    by: f64,
                    bz: f64,
                    rb: f64,
                }
                let make_cap = |a: ProjPt, ra: f64, b: ProjPt, rb: f64| SproutCap {
                    ax: a.x,
                    ay: a.y,
                    az: a.depth,
                    ra,
                    bx: b.x,
                    by: b.y,
                    bz: b.depth,
                    rb,
                };

                let s_p0 = hp(0.0, -1.0, 0.0);
                let s_p1 = add(hp(0.4, 5.8, 0.1), sway_w, 0.45);
                let s_p2 = add(hp(0.9, 11.4, 0.2), sway_w, 0.85);
                const STEM_N: usize = 5;
                let mut stem_pts = [ProjPt {
                    x: 0.0,
                    y: 0.0,
                    depth: 0.0,
                }; STEM_N + 1];
                let mut stem_r = [0.0; STEM_N + 1];
                for i in 0..=STEM_N {
                    let t = i as f64 / STEM_N as f64;
                    stem_pts[i] = project(bez(s_p0, s_p1, s_p2, t));
                    stem_r[i] = mix(1.50, 1.25, t);
                }
                let mut stem_caps = [make_cap(stem_pts[0], 1.0, stem_pts[0], 1.0); STEM_N];
                for i in 0..STEM_N {
                    stem_caps[i] = make_cap(stem_pts[i], stem_r[i], stem_pts[i + 1], stem_r[i + 1]);
                }

                // Left & right silky-smooth 3D arching teardrop leaves (8 fine segments along curved 3D Bezier
                // spine with continuous `sin(t * PI)^0.72` leaf-blade width profile — ZERO capsule beading at 360°!)
                const LEAF_N: usize = 8;
                let build_leaf = |p0: Vec3, p1: Vec3, p2: Vec3, r_max: f64| -> [SproutCap; LEAF_N] {
                    let mut pts = [ProjPt {
                        x: 0.0,
                        y: 0.0,
                        depth: 0.0,
                    }; LEAF_N + 1];
                    let mut rad = [0.0; LEAF_N + 1];
                    for i in 0..=LEAF_N {
                        let t = i as f64 / LEAF_N as f64;
                        pts[i] = project(bez(p0, p1, p2, t));
                        let env = (t * PI).sin().max(0.0).powf(0.72);
                        rad[i] = (0.85 + (r_max - 0.85) * env) * (1.0 - 0.12 * t);
                    }
                    let mut caps = [make_cap(pts[0], 1.0, pts[0], 1.0); LEAF_N];
                    for i in 0..LEAF_N {
                        caps[i] = make_cap(pts[i], rad[i], pts[i + 1], rad[i + 1]);
                    }
                    caps
                };
                let leaf_l = build_leaf(
                    s_p2,
                    add(hp(-4.2, 16.0, 0.9), sway_w, 0.95),
                    add(hp(-9.2, 13.8, 1.2), sway_w, 1.00),
                    3.05,
                );
                let leaf_r = build_leaf(
                    s_p2,
                    add(hp(5.4, 15.6, -0.5), sway_w, 0.95),
                    add(hp(10.6, 13.0, -0.8), sway_w, 1.00),
                    3.20,
                );

                let eval_part = |caps: &[SproutCap], k_sm: f64, u: f64, v: f64| -> (f64, f64, f64) {
                    let mut d = 1e9_f64;
                    let mut ws = 0.0_f64;
                    let mut z_acc = 0.0_f64;
                    let mut r_acc = 0.0_f64;
                    let mut c_dist = 1e9_f64;
                    for cp in caps {
                        let dx = cp.bx - cp.ax;
                        let dy = cp.by - cp.ay;
                        let l2 = dx * dx + dy * dy;
                        let t = if l2 > 1e-6 {
                            (((u - cp.ax) * dx + (v - cp.ay) * dy) / l2).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let cx = cp.ax + dx * t;
                        let cy = cp.ay + dy * t;
                        let cz = cp.az + (cp.bz - cp.az) * t;
                        let rc = cp.ra + (cp.rb - cp.ra) * t;
                        let dist = (u - cx).hypot(v - cy);
                        let di = dist - rc;
                        if dist < c_dist {
                            c_dist = dist;
                        }
                        if d > 1e8 {
                            d = di;
                        } else if k_sm > 0.0 {
                            let h = (k_sm - (di - d).abs()).max(0.0) / k_sm;
                            d = di.min(d) - h * h * k_sm * 0.25;
                        } else {
                            d = d.min(di);
                        }
                        let arg = di.max(0.0) * (1.0 / 1.6) + (dist / (rc + 2.0)).powi(2) * 0.5;
                        let tx_w = 1.0 + arg * 0.25;
                        let tx2 = tx_w * tx_w;
                        let w = 1.0 / (tx2 * tx2);
                        ws += w;
                        z_acc += w * cz;
                        r_acc += w * rc;
                    }
                    let base_z = if ws > 1e-12 { z_acc / ws } else { -1e9 };
                    let r_eff = if ws > 1e-12 {
                        (r_acc / ws).max(0.8)
                    } else {
                        1.2
                    };
                    let inside = (-d).max(0.0);
                    let h_in = inside.min(r_eff);
                    let dome = (h_in * (2.0 * r_eff - h_in)).max(0.0).sqrt();
                    (d, base_z + dome, c_dist / r_eff.max(1e-3))
                };

                let mut u_min = f64::INFINITY;
                let mut u_max = f64::NEG_INFINITY;
                let mut v_min = f64::INFINITY;
                let mut v_max = f64::NEG_INFINITY;
                for cp in stem_caps.iter().chain(leaf_l.iter()).chain(leaf_r.iter()) {
                    u_min = u_min.min(cp.ax - cp.ra).min(cp.bx - cp.rb);
                    u_max = u_max.max(cp.ax + cp.ra).max(cp.bx + cp.rb);
                    v_min = v_min.min(cp.ay - cp.ra).min(cp.by - cp.rb);
                    v_max = v_max.max(cp.ay + cp.ra).max(cp.by + cp.rb);
                }

                if pass == AccPass::Outline {
                    let Some(sc) = sticker_col else {
                        ctx.restore();
                        return;
                    };
                    // Trace exact smooth SDF outline around VISIBLE parts of the stem & both curved 3D leaves
                    // (zero outline breakthrough by curved leaves AND zero phantom bump when hidden behind body!)
                    let pad = OUTLINE + 2.5;
                    let gs = 0.55_f64;
                    let gx = u_min - pad;
                    let gy = v_min - pad;
                    let gw = (((u_max - u_min + pad * 2.0) / gs).ceil() as usize + 2).max(4);
                    let gh = (((v_max - v_min + pad * 2.0) / gs).ceil() as usize + 2).max(4);
                    let n_aux = gw * gh;
                    self.aux_field.resize(n_aux, FAR_VAL);
                    self.aux_field[..n_aux].fill(FAR_VAL);
                    let mut any_vis = false;
                    // First mark exact visible sprout core pixels (`vis > 0.15`), then compute Euclidean/SDF outline
                    for y in 0..gh {
                        let v = gy + y as f64 * gs;
                        let row = y * gw;
                        for x in 0..gw {
                            let u = gx + x as f64 * gs;
                            let (ds, zs, _) = eval_part(&stem_caps, 0.4, u, v);
                            let (dl, zl, _) = eval_part(&leaf_l, 0.0, u, v);
                            let (dr, zr, _) = eval_part(&leaf_r, 0.0, u, v);
                            let (d_min, z_best) = if ds <= dl && ds <= dr {
                                (ds, zs)
                            } else if dl <= dr {
                                (dl, zl)
                            } else {
                                (dr, zr)
                            };
                            if d_min <= OUTLINE + 1.5 {
                                let (in_fur, occ) = self.body_occlusion_at(u, v);
                                if d_min <= 0.15 && !(in_fur > 0.70 && occ > z_best + 0.65) {
                                    any_vis = true;
                                }
                                // Push strictly occluded interior points out of the outline field so a hidden sprout
                                // can NEVER poke a phantom white bump outside the body silhouette!
                                if in_fur > 0.80 && occ > z_best + 1.25 {
                                    self.aux_field[row + x] = (d_min + OUTLINE + 2.0) as f32;
                                } else {
                                    self.aux_field[row + x] = d_min as f32;
                                }
                            }
                        }
                    }
                    if any_vis {
                        self.aux_link.resize(n_aux * 2, -1);
                        let loops = Self::trace_buf(
                            &self.aux_field[..n_aux],
                            &mut self.aux_link[..(n_aux * 2)],
                            &mut self.trace_tmp,
                            gw,
                            gh,
                            gx,
                            gy,
                            gs,
                            (OUTLINE + 0.15) as f32,
                            2,
                            None,
                        );
                        ctx.set_fill_style(sc);
                        Self::curves(ctx, &loops);
                        ctx.fill();
                    }
                } else {
                    let [sx, ky, kx, sy, tx, ty] = ctx.current_transform();
                    let det = sx * sy - kx * ky;
                    if det.abs() <= 1e-8 {
                        ctx.restore();
                        return;
                    }
                    let inv_det = 1.0 / det;
                    let px_scale = sx.hypot(ky).max(0.1);
                    let aa_rig = (0.72 / px_scale).clamp(0.14, 0.85);
                    let margin = 1.5;
                    let corners = [
                        (u_min - margin, v_min - margin),
                        (u_max + margin, v_min - margin),
                        (u_max + margin, v_max + margin),
                        (u_min - margin, v_max + margin),
                    ];
                    let mut px_min = f64::INFINITY;
                    let mut py_min = f64::INFINITY;
                    let mut px_max = f64::NEG_INFINITY;
                    let mut py_max = f64::NEG_INFINITY;
                    for (cu, cv) in corners {
                        let px = sx * cu + kx * cv + tx;
                        let py = ky * cu + sy * cv + ty;
                        px_min = px_min.min(px);
                        py_min = py_min.min(py);
                        px_max = px_max.max(px);
                        py_max = py_max.max(py);
                    }
                    let pw = ctx.width() as usize;
                    let ph = ctx.height() as usize;
                    let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
                    let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
                    let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
                    let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;
                    if x0 < x1 && y0 < y1 {
                        let lx = -0.34_f64;
                        let ly = 0.56_f64;
                        let lz = 0.755_f64;
                        let hx = -0.185_f64;
                        let hy = 0.305_f64;
                        let hz = 0.934_f64;
                        let eps = 0.32_f64;
                        let g_alpha = ctx.global_alpha();
                        let data = ctx.pixmap.data_mut();

                        for py in y0..y1 {
                            let pdy = py as f64 + 0.5 - ty;
                            let row_off = py * pw * 4;
                            for px in x0..x1 {
                                let pdx = px as f64 + 0.5 - tx;
                                let u = (sy * pdx - kx * pdy) * inv_det;
                                let v = (-ky * pdx + sx * pdy) * inv_det;

                                let (ds, zs, _) = eval_part(&stem_caps, 0.4, u, v);
                                let (dl, zl, cl) = eval_part(&leaf_l, 0.0, u, v);
                                let (dr, zr, cr) = eval_part(&leaf_r, 0.0, u, v);
                                if ds > aa_rig && dl > aa_rig && dr > aa_rig {
                                    continue;
                                }

                                // Sort overlapping {stem, left_leaf, right_leaf} strictly back-to-front by 3D depth!
                                let mut parts: [(f64, f64, f64, u8); 3] = [
                                    (zs, ds, 1.0, 0),
                                    (zl, dl, cl, 1),
                                    (zr, dr, cr, 2),
                                ];
                                if parts[0].0 > parts[1].0 {
                                    parts.swap(0, 1);
                                }
                                if parts[1].0 > parts[2].0 {
                                    parts.swap(1, 2);
                                }
                                if parts[0].0 > parts[1].0 {
                                    parts.swap(0, 1);
                                }

                                let (in_fur, occ) = self.body_occlusion_at(u, v);
                                let idx = row_off + px * 4;

                                for (z_surf, d_sdf, c_norm, kind) in parts {
                                    if d_sdf > aa_rig {
                                        continue;
                                    }
                                    let cov = smooth(-d_sdf, -aa_rig, aa_rig);
                                    if cov <= 0.002 {
                                        continue;
                                    }
                                    let vis = if in_fur > 0.002 && occ > z_surf + 0.06 {
                                        1.0 - in_fur * smooth(occ - z_surf, 0.06, 1.05)
                                    } else {
                                        1.0
                                    };
                                    let a_f = (cov * vis * g_alpha).clamp(0.0, 1.0);
                                    if a_f <= 0.002 {
                                        continue;
                                    }

                                    // Analytical 3D normal from smooth capsule dome heightfield
                                    let (caps_ref, k_sm): (&[SproutCap], f64) = match kind {
                                        0 => (&stem_caps, 0.4),
                                        1 => (&leaf_l, 0.0),
                                        _ => (&leaf_r, 0.0),
                                    };
                                    let (_, z_xp, _) = eval_part(caps_ref, k_sm, u + eps, v);
                                    let (_, z_xm, _) = eval_part(caps_ref, k_sm, u - eps, v);
                                    let (_, z_yp, _) = eval_part(caps_ref, k_sm, u, v + eps);
                                    let (_, z_ym, _) = eval_part(caps_ref, k_sm, u, v - eps);
                                    let dz_du = (z_xp - z_xm) / (2.0 * eps);
                                    let dz_dv = (z_yp - z_ym) / (2.0 * eps);
                                    let n_len = (dz_du * dz_du + dz_dv * dz_dv + 1.0).sqrt();
                                    let nx = -dz_du / n_len;
                                    let ny = dz_dv / n_len;
                                    let nz = 1.0 / n_len;

                                    let ndl = nx * lx + ny * ly + nz * lz;
                                    let wrap = (ndl * 0.56 + 0.44).clamp(0.0, 1.0);
                                    let shade = wrap.powf(0.88);
                                    let spec = (nx * hx + ny * hy + nz * hz).max(0.0).powf(16.0);
                                    let edge = (1.0 - nz).powf(2.2);

                                    let (r_c, g_c, b_c) = if kind == 0 {
                                        // Rich botanical stem green
                                        let r = mix(56.0, 102.0, shade) + spec * 32.0 - edge * 22.0;
                                        let g = mix(106.0, 168.0, shade) + spec * 38.0 - edge * 28.0;
                                        let b = mix(42.0, 74.0, shade) + spec * 24.0 - edge * 18.0;
                                        (r.clamp(0.0, 255.0), g.clamp(0.0, 255.0), b.clamp(0.0, 255.0))
                                    } else {
                                        // Fresh plush spring leaf green + delicate centerline midrib highlight + dark rim
                                        let vein = (1.0 - smooth(c_norm, 0.04, 0.24)) * 0.22;
                                        let r = mix(64.0, 146.0, shade) + vein * 45.0 + spec * 55.0 - edge * 34.0;
                                        let g = mix(138.0, 224.0, shade) + vein * 36.0 + spec * 62.0 - edge * 48.0;
                                        let b = mix(44.0, 92.0, shade) + vein * 20.0 + spec * 38.0 - edge * 26.0;
                                        (r.clamp(0.0, 255.0), g.clamp(0.0, 255.0), b.clamp(0.0, 255.0))
                                    };

                                    let inv = 1.0 - a_f;
                                    data[idx] = (r_c * a_f + data[idx] as f64 * inv)
                                        .round()
                                        .clamp(0.0, 255.0) as u8;
                                    data[idx + 1] = (g_c * a_f + data[idx + 1] as f64 * inv)
                                        .round()
                                        .clamp(0.0, 255.0) as u8;
                                    data[idx + 2] = (b_c * a_f + data[idx + 2] as f64 * inv)
                                        .round()
                                        .clamp(0.0, 255.0) as u8;
                                    data[idx + 3] = (a_f * 255.0 + data[idx + 3] as f64 * inv)
                                        .round()
                                        .clamp(0.0, 255.0) as u8;
                                }
                            }
                        }
                    }
                }
            }
            Accessory::Eyeball => {
                if pass == AccPass::BehindHead {
                    ctx.restore();
                    return;
                }
                // Cute glossy 3D red-iris Eyeball ornament perched on top of the head, slightly shifted
                // to the viewer's right (`+x`), with true 3D head-coupled iris gaze & pixel-exact 3D Z-buffer
                // occlusion against ALL 9 body parts (zero body/ear clipping & zero outline piercing!).
                let sd = prof.skull_dim;
                let r_eye = 7.4;
                // Anchor on the upper-right crown surface and embed 22% snugly so it never floats with a gap
                let (anc_x, anc_z) = if is_tall_ears {
                    (4.5, 4.8)
                } else {
                    (6.0, 2.4)
                };
                let sy_surf = sd[1]
                    * (1.0 - (anc_x / sd[0]).powi(2) - (anc_z / sd[2]).powi(2))
                        .max(0.0)
                        .sqrt();
                let n_surf = nrm(
                    v3(
                        anc_x / (sd[0] * sd[0]),
                        sy_surf / (sd[1] * sd[1]),
                        anc_z / (sd[2] * sd[2]),
                    ),
                    v3(0.0, 1.0, 0.0),
                );
                let eye_c_local = add(v3(anc_x, sy_surf, anc_z), n_surf, r_eye * 0.78);
                let eye_c = add(
                    sk.hp(eye_c_local.x, eye_c_local.y, eye_c_local.z),
                    sway_w,
                    0.06,
                );
                let q_eye = project(eye_c);

                if pass == AccPass::Outline {
                    let Some(sc) = sticker_col else {
                        ctx.restore();
                        return;
                    };
                    // Emit exact `r_eye + OUTLINE` sticker halo ONLY when at least part of the eyeball is visible!
                    let samples = [
                        (q_eye.x, q_eye.y, q_eye.depth + r_eye),
                        (q_eye.x - r_eye * 0.78, q_eye.y, q_eye.depth + r_eye * 0.62),
                        (q_eye.x + r_eye * 0.78, q_eye.y, q_eye.depth + r_eye * 0.62),
                        (q_eye.x, q_eye.y - r_eye * 0.78, q_eye.depth + r_eye * 0.62),
                        (q_eye.x, q_eye.y + r_eye * 0.78, q_eye.depth + r_eye * 0.62),
                    ];
                    let any_vis = samples.iter().any(|&(su, sv, sz)| {
                        let (in_fur, occ) = self.body_occlusion_at(su, sv);
                        !(in_fur > 0.78 && occ > sz + 0.65)
                    });
                    if any_vis {
                        ctx.set_fill_style(sc);
                        ctx.begin_path();
                        ctx.arc(q_eye.x, q_eye.y, r_eye + OUTLINE, 0.0, TAU);
                        ctx.fill();
                    }
                } else {
                    let [sx, ky, kx, sy, tx, ty] = ctx.current_transform();
                    let det = sx * sy - kx * ky;
                    if det.abs() <= 1e-8 {
                        ctx.restore();
                        return;
                    }
                    let inv_det = 1.0 / det;
                    let px_scale = sx.hypot(ky).max(0.1);
                    let aa_rig = (0.72 / px_scale).clamp(0.14, 0.85);
                    let margin = r_eye + 1.5;
                    let corners = [
                        (q_eye.x - margin, q_eye.y - margin),
                        (q_eye.x + margin, q_eye.y - margin),
                        (q_eye.x + margin, q_eye.y + margin),
                        (q_eye.x - margin, q_eye.y + margin),
                    ];
                    let mut px_min = f64::INFINITY;
                    let mut py_min = f64::INFINITY;
                    let mut px_max = f64::NEG_INFINITY;
                    let mut py_max = f64::NEG_INFINITY;
                    for (cu, cv) in corners {
                        let px = sx * cu + kx * cv + tx;
                        let py = ky * cu + sy * cv + ty;
                        px_min = px_min.min(px);
                        py_min = py_min.min(py);
                        px_max = px_max.max(px);
                        py_max = py_max.max(py);
                    }
                    let pw = ctx.width() as usize;
                    let ph = ctx.height() as usize;
                    let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
                    let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
                    let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
                    let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;

                    // True 3D iris orientation coupled to the head (looking forward, slightly tilted up & right)
                    let gaze_loc = nrm(v3(0.08, 0.14, 0.985), v3(0.0, 0.0, 1.0));
                    let right_loc = nrm(cross(v3(0.0, 1.0, 0.0), gaze_loc), v3(1.0, 0.0, 0.0));
                    let up_loc = nrm(cross(gaze_loc, right_loc), v3(0.0, 1.0, 0.0));
                    let to_world_dir = |v: Vec3| -> Vec3 {
                        nrm_z(v3(
                            sk.head_axes.x.x * v.x + sk.head_axes.y.x * v.y + sk.head_axes.z.x * v.z,
                            sk.head_axes.x.y * v.x + sk.head_axes.y.y * v.y + sk.head_axes.z.y * v.z,
                            sk.head_axes.x.z * v.x + sk.head_axes.y.z * v.y + sk.head_axes.z.z * v.z,
                        ))
                    };
                    let ew_x = to_world_dir(right_loc);
                    let ew_y = to_world_dir(up_loc);
                    let ew_z = to_world_dir(gaze_loc);
                    let seat_up_w = to_world_dir(n_surf);

                    let lx = -0.34_f64;
                    let ly = 0.56_f64;
                    let lz = 0.755_f64;
                    let hx = -0.185_f64;
                    let hy = 0.305_f64;
                    let hz = 0.934_f64;
                    let g_alpha = ctx.global_alpha();
                    let data = ctx.pixmap.data_mut();

                    if x0 < x1 && y0 < y1 {
                        for py in y0..y1 {
                            let pdy = py as f64 + 0.5 - ty;
                            let row_off = py * pw * 4;
                            for px in x0..x1 {
                                let pdx = px as f64 + 0.5 - tx;
                                let u = (sy * pdx - kx * pdy) * inv_det;
                                let v = (-ky * pdx + sx * pdy) * inv_det;

                                let dist = (u - q_eye.x).hypot(v - q_eye.y);
                                let d_sdf = dist - r_eye;
                                if d_sdf > aa_rig {
                                    continue;
                                }
                                let cov = smooth(-d_sdf, -aa_rig, aa_rig);
                                if cov <= 0.002 {
                                    continue;
                                }

                                let mut du = (u - q_eye.x) / r_eye;
                                let mut dv = (v - q_eye.y) / r_eye;
                                let r2 = du * du + dv * dv;
                                let dz = if r2 < 1.0 {
                                    (1.0 - r2).sqrt()
                                } else {
                                    let inv = 1.0 / r2.sqrt().max(1e-6);
                                    du *= inv;
                                    dv *= inv;
                                    0.0
                                };

                                // Pixel-exact 3D Z-buffer test against ALL 9 body parts (incl. metaball fillets!)
                                let surf_z = q_eye.depth + dz * r_eye;
                                let (in_fur, occ) = self.body_occlusion_at(u, v);
                                let vis = if in_fur > 0.002 && occ > surf_z + 0.06 {
                                    1.0 - in_fur * smooth(occ - surf_z, 0.06, 1.05)
                                } else {
                                    1.0
                                };
                                let a_f = (cov * vis * g_alpha).clamp(0.0, 1.0);
                                if a_f <= 0.002 {
                                    continue;
                                }

                                // Screen-space studio normal + exact world-space normal
                                let snx = du;
                                let sny = -dv;
                                let snz = dz;
                                let n_w = v3(du, -dv * ce_v + dz * se_v, dv * se_v + dz * ce_v);
                                let ex = dot(n_w, ew_x);
                                let ey = dot(n_w, ew_y);
                                let ez = dot(n_w, ew_z);
                                let seat_h = dot(n_w, seat_up_w);

                                // Glossy white porcelain sclera base with soft ambient occlusion where it meets the skull
                                let ndl = snx * lx + sny * ly + snz * lz;
                                let wrap = (ndl * 0.52 + 0.48).clamp(0.0, 1.0);
                                let shade = wrap.powf(0.84);
                                let base_ao = 1.0 - smooth(-seat_h, 0.45, 0.92) * 0.22;
                                let mut r = mix(208.0, 255.0, shade) * base_ao;
                                let mut g = mix(204.0, 252.0, shade) * base_ao;
                                let mut b = mix(218.0, 255.0, shade) * base_ao;

                                // True 3D spherical projection of the custom hand-painted red cat-slit iris (`eyeball_iris.png`)
                                let mut iris_cov = 0.0_f64;
                                if ez > 0.02 {
                                    let rho = ex.hypot(ey);
                                    let iris_r = 0.72;
                                    if rho < iris_r + 0.08 {
                                        let front_f = smooth(ez, 0.02, 0.16);
                                        if let Some(tex) = IrisTex::get() {
                                            let cx_t = (tex.w as f64 - 1.0) * 0.5;
                                            let cy_t = (tex.h as f64 - 1.0) * 0.5;
                                            let rad_t = cx_t.min(cy_t) - 1.0;
                                            let tx = cx_t + (ex / iris_r) * rad_t;
                                            let ty = cy_t - (ey / iris_r) * rad_t;
                                            let foot =
                                                (rad_t / (r_eye * iris_r * px_scale).max(1.0)) * 0.30;
                                            let s = tex.sample_aa(tx, ty, foot);
                                            let a_t = (s[3] / 255.0).clamp(0.0, 1.0) * front_f;
                                            if a_t > 0.002 {
                                                let inv_a = 1.0 / (s[3] / 255.0).max(1e-4);
                                                let mut ir = (s[0] * inv_a).clamp(0.0, 255.0);
                                                let mut ig = (s[1] * inv_a).clamp(0.0, 255.0);
                                                let mut ib = (s[2] * inv_a).clamp(0.0, 255.0);
                                                // Subtle 3D shading as the eye turns sideways, keeping the painted white catchlight crisp
                                                let is_hi = smooth(ir.min(ig).min(ib), 195.0, 240.0);
                                                let light_k = mix(mix(0.84, 1.03, wrap), 1.0, is_hi);
                                                ir = (ir * light_k).clamp(0.0, 255.0);
                                                ig = (ig * light_k).clamp(0.0, 255.0);
                                                ib = (ib * light_k).clamp(0.0, 255.0);
                                                r = mix(r, ir, a_t);
                                                g = mix(g, ig, a_t);
                                                b = mix(b, ib, a_t);
                                                iris_cov = a_t;
                                            }
                                        }
                                    }
                                }

                                // Soft wet specular on sclera (suppressed over iris so the user's painted highlight stays crisp)
                                let spec = (snx * hx + sny * hy + snz * hz).max(0.0).powf(28.0)
                                    * mix(0.38, 0.08, iris_cov);
                                let edge = (1.0 - snz).powf(2.4) * 0.54;
                                let r_c = (mix(r + spec * 255.0, 92.0, edge)).clamp(0.0, 255.0);
                                let g_c = (mix(g + spec * 255.0, 84.0, edge)).clamp(0.0, 255.0);
                                let b_c = (mix(b + spec * 255.0, 104.0, edge)).clamp(0.0, 255.0);

                                let idx = row_off + px * 4;
                                let inv = 1.0 - a_f;
                                data[idx] = (r_c * a_f + data[idx] as f64 * inv)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 1] = (g_c * a_f + data[idx + 1] as f64 * inv)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 2] = (b_c * a_f + data[idx + 2] as f64 * inv)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 3] = (a_f * 255.0 + data[idx + 3] as f64 * inv)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                }
            }
            Accessory::Teeth => {
                if pass == AccPass::BehindHead {
                    ctx.restore();
                    return;
                }
                // `Teeth` on Doknyang pairs the glossy forehead molar teeth WITH the top Eyeball!
                self.draw_accessory(
                    ctx,
                    sk,
                    prof,
                    Accessory::Eyeball,
                    sway_local,
                    sticker_col,
                    pass,
                );
                // Doknyang-exclusive pair of glossy 3D miniature molar teeth (white enamel crown +
                // coral-crimson forked roots, matching Attachment 2) pinned staggered on the upper-left
                // forehead directly beneath the folded right ear (matching Attachment 3).
                let sd = prof.skull_dim;
                let to_world_dir = |v: Vec3| -> Vec3 {
                    nrm_z(v3(
                        sk.head_axes.x.x * v.x + sk.head_axes.y.x * v.y + sk.head_axes.z.x * v.z,
                        sk.head_axes.x.y * v.x + sk.head_axes.y.y * v.y + sk.head_axes.z.y * v.z,
                        sk.head_axes.x.z * v.x + sk.head_axes.y.z * v.y + sk.head_axes.z.z * v.z,
                    ))
                };

                // `(anc_x, anc_y, tilt_cw_rad, scale)` on Doknyang's upper-left forehead (`x < 0`)
                // positioned slightly higher beneath the folded ear alongside the right-side Eyeball (Attachment 3)
                let specs: [(f64, f64, f64, f64); 2] = [
                    (-15.4, 9.6, 0.27, 0.90), // outer-left lower tooth tilted gently clockwise
                    (-9.0, 12.6, 0.08, 0.96), // inner-right higher tooth nearly upright
                ];

                struct ToothGeom {
                    origin: Vec3,
                    tx: Vec3,
                    ty: Vec3,
                    tz: Vec3,
                    sc: f64,
                    mid_depth: f64,
                    u_min: f64,
                    u_max: f64,
                    v_min: f64,
                    v_max: f64,
                    d_min: f64,
                    d_max: f64,
                }

                let mut teeth: Vec<ToothGeom> = Vec::with_capacity(2);
                for &(ax, ay, tilt, sc_t) in &specs {
                    let az = sd[2]
                        * (1.0 - (ax / sd[0]).powi(2) - (ay / sd[1]).powi(2))
                            .max(0.05)
                            .sqrt();
                    let n_loc = nrm(
                        v3(
                            ax / (sd[0] * sd[0]),
                            ay / (sd[1] * sd[1]),
                            az / (sd[2] * sd[2]),
                        ),
                        v3(0.0, 0.0, 1.0),
                    );
                    let up_ref = v3(0.0, 1.0, 0.0);
                    let right_base = nrm(cross(up_ref, n_loc), v3(1.0, 0.0, 0.0));
                    let up_base = nrm(cross(n_loc, right_base), up_ref);
                    let (st, ct) = tilt.sin_cos();
                    let ty_loc = add(
                        v3(up_base.x * ct, up_base.y * ct, up_base.z * ct),
                        right_base,
                        st,
                    );
                    let tx_loc = add(
                        v3(right_base.x * ct, right_base.y * ct, right_base.z * ct),
                        up_base,
                        -st,
                    );

                    let origin = add(sk.hp(ax, ay, az), to_world_dir(n_loc), 0.28 * sc_t);
                    let tx = to_world_dir(tx_loc);
                    let ty = to_world_dir(ty_loc);
                    let tz = to_world_dir(n_loc);
                    let mid_depth = project(origin).depth;

                    let mut u_min = f64::INFINITY;
                    let mut u_max = f64::NEG_INFINITY;
                    let mut v_min = f64::INFINITY;
                    let mut v_max = f64::NEG_INFINITY;
                    let mut d_min = f64::INFINITY;
                    let mut d_max = f64::NEG_INFINITY;
                    for &cx in &[-3.4 * sc_t, 3.4 * sc_t] {
                        for &cy in &[-5.6 * sc_t, 5.4 * sc_t] {
                            for &cz in &[-1.8 * sc_t, 2.2 * sc_t] {
                                let p = add(add(add(origin, tx, cx), ty, cy), tz, cz);
                                let q = project(p);
                                u_min = u_min.min(q.x);
                                u_max = u_max.max(q.x);
                                v_min = v_min.min(q.y);
                                v_max = v_max.max(q.y);
                                d_min = d_min.min(q.depth);
                                d_max = d_max.max(q.depth);
                            }
                        }
                    }
                    teeth.push(ToothGeom {
                        origin,
                        tx,
                        ty,
                        tz,
                        sc: sc_t,
                        mid_depth,
                        u_min,
                        u_max,
                        v_min,
                        v_max,
                        d_min,
                        d_max,
                    });
                }

                teeth.sort_by(|a, b| {
                    a.mid_depth
                        .partial_cmp(&b.mid_depth)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });

                let cap_dist = |px: f64, py: f64, ax: f64, ay: f64, ra: f64, bx: f64, by: f64, rb: f64| -> f64 {
                    let dx = bx - ax;
                    let dy = by - ay;
                    let l2 = dx * dx + dy * dy;
                    let t = if l2 > 1e-6 {
                        (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    (px - (ax + dx * t)).hypot(py - (ay + dy * t)) - mix(ra, rb, t)
                };
                let smin = |a: f64, b: f64, k: f64| -> f64 {
                    let h = (k - (a - b).abs()).max(0.0) / k;
                    a.min(b) - h * h * k * 0.25
                };

                // Sculpted 3D chibi molar SDF: plump double-cusp white crown + 2 tapered forked crimson roots
                let eval_tooth = |lx: f64, ly: f64, lz: f64, sc_t: f64| -> (f64, f64, f64) {
                    let inv_s = 1.0 / sc_t;
                    let x = lx * inv_s;
                    let y = ly * inv_s;
                    let z = lz * inv_s;

                    // Double-cusp rounded molar crown
                    let c_l = cap_dist(x, y, -1.10, 3.05, 1.62, -0.95, 0.35, 1.38);
                    let c_r = cap_dist(x, y, 1.10, 3.00, 1.60, 0.95, 0.35, 1.38);
                    let crown = smin(c_l, c_r, 1.15);

                    // Forked tapered molar roots (left slightly longer for natural illustrated silhouette)
                    let r_l = cap_dist(x, y, -1.05, 0.15, 1.15, -1.55, -4.85, 0.36);
                    let r_r = cap_dist(x, y, 1.05, 0.15, 1.12, 1.52, -4.35, 0.36);
                    let roots = r_l.min(r_r);

                    let d2 = smin(crown, roots, 0.65);
                    let half_t = mix(0.52, 0.94, smooth(y, -4.5, 2.5));
                    let rb = (0.42_f64).min(half_t * 0.88);
                    let dz = z.abs() - (half_t - rb).max(0.06);
                    let d3 = ((d2 + rb).max(0.0).hypot(dz.max(0.0)) + (d2 + rb).max(dz).min(0.0)
                        - rb)
                        * sc_t;
                    (d3, x, y)
                };

                if pass == AccPass::Outline {
                    let Some(sc) = sticker_col else {
                        ctx.restore();
                        return;
                    };
                    for tg in &teeth {
                        let q_c = project(add(tg.origin, tg.tz, 0.75 * tg.sc));
                        let (in_fur, occ) = self.body_occlusion_at(q_c.x, q_c.y);
                        if in_fur > 0.78 && occ > q_c.depth + 0.55 {
                            continue;
                        }
                        let q_top = project(add(tg.origin, tg.ty, 2.3 * tg.sc));
                        let q_bot = project(add(tg.origin, tg.ty, -2.9 * tg.sc));
                        ctx.set_stroke_style(sc);
                        ctx.set_round_caps_joins();
                        ctx.set_line_width((1.75 * tg.sc + OUTLINE) * 2.0);
                        ctx.begin_path();
                        ctx.move_to(q_top.x, q_top.y);
                        ctx.line_to(q_bot.x, q_bot.y);
                        ctx.stroke();
                    }
                } else {
                    let [sx, ky, kx, sy, tx_m, ty_m] = ctx.current_transform();
                    let det = sx * sy - kx * ky;
                    if det.abs() <= 1e-8 {
                        ctx.restore();
                        return;
                    }
                    let inv_det = 1.0 / det;
                    let px_scale = sx.hypot(ky).max(0.1);
                    let aa_rig = (0.68 / px_scale).clamp(0.13, 0.78);
                    let pw = ctx.width() as usize;
                    let ph = ctx.height() as usize;
                    let rd_w = v3(0.0, se_v, ce_v);
                    let lx_l = -0.34_f64;
                    let ly_l = 0.56_f64;
                    let lz_l = 0.755_f64;
                    let hx_l = -0.185_f64;
                    let hy_l = 0.305_f64;
                    let hz_l = 0.934_f64;
                    let skip_skull = 1u32 << PART_SKULL;
                    let only_skull_skip = !(1u32 << PART_SKULL);
                    let g_alpha = ctx.global_alpha();
                    let data = ctx.pixmap.data_mut();

                    for tg in &teeth {
                        let margin = 1.2;
                        let corners = [
                            (tg.u_min - margin, tg.v_min - margin),
                            (tg.u_max + margin, tg.v_min - margin),
                            (tg.u_max + margin, tg.v_max + margin),
                            (tg.u_min - margin, tg.v_max + margin),
                        ];
                        let mut px_min = f64::INFINITY;
                        let mut py_min = f64::INFINITY;
                        let mut px_max = f64::NEG_INFINITY;
                        let mut py_max = f64::NEG_INFINITY;
                        for (cu, cv) in corners {
                            let px = sx * cu + kx * cv + tx_m;
                            let py = ky * cu + sy * cv + ty_m;
                            px_min = px_min.min(px);
                            py_min = py_min.min(py);
                            px_max = px_max.max(px);
                            py_max = py_max.max(py);
                        }
                        let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
                        let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
                        let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
                        let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;
                        if x0 >= x1 || y0 >= y1 {
                            continue;
                        }

                        let ldx = dot(rd_w, tg.tx);
                        let ldy = dot(rd_w, tg.ty);
                        let ldz = dot(rd_w, tg.tz);

                        for py in y0..y1 {
                            let pdy = py as f64 + 0.5 - ty_m;
                            let row_off = py * pw * 4;
                            for px in x0..x1 {
                                let pdx = px as f64 + 0.5 - tx_m;
                                let u = (sy * pdx - kx * pdy) * inv_det;
                                let v = (-ky * pdx + sx * pdy) * inv_det;

                                let occ_other = self.depth_at(u, v, skip_skull);
                                let occ_skull = self.depth_at(u, v, only_skull_skip);
                                let d_stop =
                                    tg.d_min.max(occ_other - 1.2).max(occ_skull - 1.4);
                                if tg.d_max < d_stop {
                                    continue;
                                }

                                let rel = v3(
                                    u - tg.origin.x,
                                    -v * ce_v - tg.origin.y,
                                    v * se_v - tg.origin.z,
                                );
                                let lox = dot(rel, tg.tx);
                                let loy = dot(rel, tg.ty);
                                let loz = dot(rel, tg.tz);

                                let mut d = tg.d_max;
                                let mut prev_d = tg.d_max;
                                let mut min_sdf = f64::INFINITY;
                                let mut best_d = tg.d_max;
                                let mut hit = false;

                                for _ in 0..22 {
                                    let sd = eval_tooth(
                                        lox + ldx * d,
                                        loy + ldy * d,
                                        loz + ldz * d,
                                        tg.sc,
                                    )
                                    .0;
                                    if sd < min_sdf {
                                        min_sdf = sd;
                                        best_d = d;
                                    }
                                    if sd <= 0.0 {
                                        let mut lo_b = d;
                                        let mut hi_b = prev_d;
                                        for _ in 0..4 {
                                            let mid = 0.5 * (lo_b + hi_b);
                                            let ms = eval_tooth(
                                                lox + ldx * mid,
                                                loy + ldy * mid,
                                                loz + ldz * mid,
                                                tg.sc,
                                            )
                                            .0;
                                            if ms <= 0.0 {
                                                lo_b = mid;
                                            } else {
                                                hi_b = mid;
                                            }
                                        }
                                        best_d = 0.5 * (lo_b + hi_b);
                                        for &probe in &[0.45, 1.10, 1.90] {
                                            let dp = best_d - probe * aa_rig;
                                            let ps = eval_tooth(
                                                lox + ldx * dp,
                                                loy + ldy * dp,
                                                loz + ldz * dp,
                                                tg.sc,
                                            )
                                            .0;
                                            if ps < min_sdf {
                                                min_sdf = ps;
                                            }
                                        }
                                        hit = true;
                                        break;
                                    }
                                    prev_d = d;
                                    d -= (sd * 0.85).max(0.24);
                                    if d < d_stop {
                                        break;
                                    }
                                }

                                if !hit && min_sdf > aa_rig {
                                    continue;
                                }
                                let cov = smooth(-min_sdf, -aa_rig, aa_rig);
                                if cov <= 0.002 {
                                    continue;
                                }

                                let surf_z = best_d;
                                let vis_other = if occ_other > surf_z + 0.08 {
                                    1.0 - smooth(occ_other - surf_z, 0.08, 1.0)
                                } else {
                                    1.0
                                };
                                let vis_skull = if occ_skull > surf_z + 0.55 {
                                    1.0 - smooth(occ_skull - surf_z, 0.55, 1.40)
                                } else {
                                    1.0
                                };
                                let a_f =
                                    (cov * vis_other.min(vis_skull) * g_alpha).clamp(0.0, 1.0);
                                if a_f <= 0.002 {
                                    continue;
                                }

                                let lx = lox + ldx * best_d;
                                let ly = loy + ldy * best_d;
                                let lz = loz + ldz * best_d;
                                let (_, ux, uy) = eval_tooth(lx, ly, lz, tg.sc);

                                let eps = 0.05;
                                let gx = eval_tooth(lx + eps, ly, lz, tg.sc).0
                                    - eval_tooth(lx - eps, ly, lz, tg.sc).0;
                                let gy = eval_tooth(lx, ly + eps, lz, tg.sc).0
                                    - eval_tooth(lx, ly - eps, lz, tg.sc).0;
                                let gz = eval_tooth(lx, ly, lz + eps, tg.sc).0
                                    - eval_tooth(lx, ly, lz - eps, tg.sc).0;
                                let gl = (gx * gx + gy * gy + gz * gz).sqrt().max(1e-6);
                                let nw = add(
                                    add(
                                        v3(
                                            tg.tx.x * (gx / gl),
                                            tg.tx.y * (gx / gl),
                                            tg.tx.z * (gx / gl),
                                        ),
                                        tg.ty,
                                        gy / gl,
                                    ),
                                    tg.tz,
                                    gz / gl,
                                );
                                let snx = nw.x;
                                let sny = nw.y * ce_v - nw.z * se_v;
                                let snz = nw.y * se_v + nw.z * ce_v;

                                let ndl = snx * lx_l + sny * ly_l + snz * lz_l;
                                let wrap = (ndl * 0.52 + 0.48).clamp(0.0, 1.0);
                                let shade = wrap.powf(0.86);
                                let spec =
                                    (snx * hx_l + sny * hy_l + snz * hz_l).max(0.0).powf(24.0);

                                // Glossy pearl-white enamel crown blending organically into coral-crimson roots
                                let mut r = mix(220.0, 255.0, shade);
                                let mut g = mix(216.0, 253.0, shade);
                                let mut b = mix(220.0, 252.0, shade);

                                // U-shaped soft rosy blush -> rich coral-red gum roots (matching Attachment 2)
                                let gum_coord = -(uy - 0.10 - 0.24 * (ux * ux) / 4.8);
                                let t_blush = smooth(gum_coord, -0.95, 0.55);
                                let t_root = smooth(gum_coord, 0.10, 1.45);
                                let t_tip = smooth(-uy, 2.6, 4.9);

                                let blush_r = mix(236.0, 248.0, shade);
                                let blush_g = mix(154.0, 178.0, shade);
                                let blush_b = mix(148.0, 172.0, shade);
                                r = mix(r, blush_r, t_blush * 0.65);
                                g = mix(g, blush_g, t_blush * 0.65);
                                b = mix(b, blush_b, t_blush * 0.65);

                                let root_r = mix(178.0, 224.0, shade);
                                let root_g = mix(54.0, 88.0, shade);
                                let root_b = mix(46.0, 74.0, shade);
                                r = mix(r, root_r, t_root);
                                g = mix(g, root_g, t_root);
                                b = mix(b, root_b, t_root);

                                r = mix(r, 148.0, t_tip * 0.35);
                                g = mix(g, 38.0, t_tip * 0.35);
                                b = mix(b, 34.0, t_tip * 0.35);

                                // Wet glossy porcelain highlight on white crown + subtle dark illustrated rim
                                let spec_k = mix(0.32, 0.10, t_root);
                                r += spec * 255.0 * spec_k;
                                g += spec * 255.0 * spec_k;
                                b += spec * 255.0 * spec_k;

                                let edge_dark = (1.0 - snz.max(0.0)).powf(2.0) * 0.66;
                                let r_c = mix(r, 48.0, edge_dark).clamp(0.0, 255.0);
                                let g_c = mix(g, 40.0, edge_dark).clamp(0.0, 255.0);
                                let b_c = mix(b, 42.0, edge_dark).clamp(0.0, 255.0);

                                let idx = row_off + px * 4;
                                let inv = 1.0 - a_f;
                                data[idx] = (r_c * a_f + data[idx] as f64 * inv)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 1] = (g_c * a_f + data[idx + 1] as f64 * inv)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 2] = (b_c * a_f + data[idx + 2] as f64 * inv)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 3] = (a_f * 255.0 + data[idx + 3] as f64 * inv)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                }
            }
            Accessory::SantaHat => {
                // True 3D bent-cone Santa Hat rendered with depth-sorted convex 2-circle tangent capsules
                // + depth-sorted pom-pom: ZERO ribbon twist, ZERO dark-red cross-stripe, and ZERO pom-pom
                // poking through the front cone at ANY 360-degree angle (including rest_yaw = -1.1 rad)!
                let brim_rx = if is_tall_ears { 8.6 } else { 11.4 };
                let brim_rz = if is_tall_ears { 8.4 } else { 10.6 };
                let cone_r0 = if is_tall_ears { 8.4 } else { 11.1 };
                let puff_scale = if is_tall_ears { 0.90 } else { 1.04 };
                let base_proj = project(hp(0.0, -0.4, 0.5));
                let p0 = hp(0.0, 0.2, 0.5);
                let p1 = add(
                    hp(if is_tall_ears { -1.4 } else { -2.0 }, 22.8, -1.8),
                    sway_w,
                    0.45,
                );
                let p2 = add(
                    hp(if is_tall_ears { -11.5 } else { -13.5 }, 13.4, -7.8),
                    sway_w,
                    1.0,
                );

                const CONE_N: usize = 24;
                let mut spine = [ProjPt {
                    x: 0.0,
                    y: 0.0,
                    depth: 0.0,
                }; CONE_N + 1];
                let mut radii = [0.0; CONE_N + 1];
                let mut min_cone_d = f64::INFINITY;
                let mut max_cone_d = f64::NEG_INFINITY;
                for i in 0..=CONE_N {
                    let t = i as f64 / CONE_N as f64;
                    spine[i] = project(bez(p0, p1, p2, t));
                    radii[i] = mix(cone_r0, 2.2, t.powf(0.84));
                    min_cone_d = min_cone_d.min(spine[i].depth);
                    max_cone_d = max_cone_d.max(spine[i].depth);
                }

                // Exact convex 2-circle external tangent capsule (never twists or self-intersects!).
                // When `cap_start == false` (near-brim segments `i < 7`), the base terminates flush along the
                // perpendicular diameter at `(x0, y0)` and ONLY the forward dome is drawn at `(x1, y1)` so ZERO
                // red pixels ever bulge backward across the white fur cuff onto the forehead (even when lying
                // sideways in `LieSide` or tilted backward!).
                let fill_capsule = |c: &mut Canvas2d,
                                    x0: f64,
                                    y0: f64,
                                    r0: f64,
                                    x1: f64,
                                    y1: f64,
                                    r1: f64,
                                    cap_start: bool| {
                    let dx = x1 - x0;
                    let dy = y1 - y0;
                    let d = dx.hypot(dy);
                    if d <= (r0 - r1).abs() + 1e-4 {
                        if cap_start {
                            let (bx, by, br) = if r0 >= r1 {
                                (x0, y0, r0)
                            } else {
                                (x1, y1, r1)
                            };
                            c.begin_path();
                            c.arc(bx, by, br, 0.0, TAU);
                            c.fill();
                        }
                        return;
                    }
                    let ux = dx / d;
                    let uy = dy / d;
                    let px = -uy;
                    let py = ux;
                    let ca = ((r0 - r1) / d).clamp(-1.0, 1.0);
                    let sa = (1.0 - ca * ca).max(0.0).sqrt();
                    let nax = ux * ca + px * sa;
                    let nay = uy * ca + py * sa;
                    let ang_u = uy.atan2(ux);
                    let alpha = ca.acos();

                    c.begin_path();
                    if cap_start {
                        c.move_to(x0 + nax * r0, y0 + nay * r0);
                        c.arc(x1, y1, r1, ang_u + alpha, ang_u - alpha);
                        c.arc(x0, y0, r0, ang_u - alpha, ang_u + alpha - TAU);
                    } else {
                        c.move_to(x0 + px * r0, y0 + py * r0);
                        c.arc(x1, y1, r1, ang_u + alpha, ang_u - alpha);
                        c.line_to(x0 - px * r0, y0 - py * r0);
                    }
                    c.close_path();
                    c.fill();
                };

                let q_tip = spine[CONE_N];
                let pom_r = 4.9;
                let skull_only_skip = !(1u32 << PART_SKULL);
                let tip_skull_d = self.depth_at(q_tip.x, q_tip.y, skull_only_skip);
                let pom_in_front =
                    tip_skull_d < -1e8 || q_tip.depth + pom_r * 0.85 >= tip_skull_d - 2.5;
                // Keep cone in front whenever the hat sits atop the head (even when running/leaning away from viewer!)
                let cone_in_front = crown_facing >= -0.45;

                const BRIM_N: usize = 36;
                let mut brim = Vec::with_capacity(BRIM_N);
                for i in 0..BRIM_N {
                    let ang = (i as f64 / BRIM_N as f64) * TAU;
                    let pt = hp(
                        brim_rx * ang.cos(),
                        -0.5 - 0.85 * ang.sin().abs(),
                        0.5 + brim_rz * ang.sin(),
                    );
                    brim.push(project(pt));
                }
                let draw_crown_cap = |c: &mut Canvas2d| {
                    c.begin_path();
                    for (i, pt) in brim.iter().enumerate() {
                        if i == 0 {
                            c.move_to(pt.x, pt.y);
                        } else {
                            c.line_to(pt.x, pt.y);
                        }
                    }
                    c.close_path();
                    c.set_fill_style(Rgba::from_hex(0xDC3538));
                    c.fill();
                };

                // Build a seamless 360-degree ring of 18 overlapping plush fur puffs split cleanly by 3D depth.
                // Camera-facing half (`front_puffs`) renders in `AccPass::Front`; far half (`back_puffs`) ALWAYS
                // renders in `AccPass::BehindHead` so rear fur puffs can NEVER poke through the forehead/head
                // at tilted poses like `LieSide` or `BellyFlutter`!
                const CUFF_N: usize = 18;
                let mut back_puffs: Vec<(ProjPt, f64)> = Vec::with_capacity(CUFF_N);
                let mut front_puffs: Vec<(ProjPt, f64)> = Vec::with_capacity(CUFF_N);
                for i in 0..CUFF_N {
                    let ang = (i as f64 / CUFF_N as f64) * TAU;
                    let pt = project(hp(
                        brim_rx * ang.cos(),
                        -0.5 - 0.85 * ang.sin().abs(),
                        0.5 + brim_rz * ang.sin(),
                    ));
                    let pr = (if i % 2 == 0 { 3.9 } else { 3.6 }) * puff_scale;
                    if pt.depth >= base_proj.depth - 0.2 {
                        front_puffs.push((pt, pr));
                    } else {
                        back_puffs.push((pt, pr * 0.92));
                    }
                }
                // Brim-down unit vector (along projected `-head_axes.y`) so cuff underside shading hugs tilted hats naturally
                let crown_0 = project(hp(0.0, 0.0, 0.0));
                let crown_1 = project(hp(0.0, 1.0, 0.0));
                let dux = crown_0.x - crown_1.x;
                let duy = crown_0.y - crown_1.y;
                let dul = dux.hypot(duy).max(1e-6);
                let (sh_x, sh_y) = (dux / dul, duy / dul);
                front_puffs.sort_by(|a, b| {
                    a.0.depth
                        .partial_cmp(&b.0.depth)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                back_puffs.sort_by(|a, b| {
                    a.0.depth
                        .partial_cmp(&b.0.depth)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });

                let draw_pom = |c: &mut Canvas2d| {
                    c.begin_path();
                    c.arc(q_tip.x, q_tip.y, pom_r, 0.0, TAU);
                    c.set_fill_style(Rgba::from_hex(0xD4D4C8));
                    c.fill();
                    c.save();
                    c.clip();
                    c.begin_path();
                    c.arc(q_tip.x - 0.9, q_tip.y - 0.9, pom_r * 0.95, 0.0, TAU);
                    c.set_fill_style(Rgba::from_hex(0xFFFFFF));
                    c.fill();
                    c.restore();
                };

                // Helper: draw all 3D cone capsules (+ optional pom-pom) sorted strictly back-to-front by 3D depth!
                let draw_cone_3d = |c: &mut Canvas2d, include_pom: bool| {
                    // Item kind: `None` = pom-pom, `Some(i)` = cone capsule `i..i+1`
                    let mut items: Vec<(f64, Option<usize>)> = Vec::with_capacity(CONE_N + 1);
                    for i in 0..CONE_N {
                        let d_mid = (spine[i].depth + spine[i + 1].depth) * 0.5;
                        items.push((d_mid, Some(i)));
                    }
                    if include_pom {
                        // Sort pom-pom by its front-ish surface (`+pom_r * 0.45`) so the round fluffy pom-pom cleanly
                        // caps the thin red cone tip (`r=2.2`) instead of letting red poke through it when bending
                        // backward (e.g. `LieSide`), while still sorting BEHIND the wide front body of the cone!
                        items.push((q_tip.depth + pom_r * 0.45, None));
                    }
                    items.sort_by(|a, b| {
                        a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)
                    });

                    let d_span = (max_cone_d - min_cone_d).max(6.0);
                    for (depth, kind) in items {
                        match kind {
                            Some(i) => {
                                let a = spine[i];
                                let b = spine[i + 1];
                                // Smooth 3D depth shading: deeper back-folded cone smoothly darkens to rich crimson,
                                // while front-facing cone stays bright vibrant Santa red (zero interior stripe!)
                                let shade = ((max_cone_d - depth) / d_span).clamp(0.0, 1.0);
                                let s = shade * shade * (3.0 - 2.0 * shade);
                                let cr = mix(222.0, 178.0, s * 0.85).round() as u8;
                                let cg = mix(54.0, 34.0, s * 0.85).round() as u8;
                                let cb = mix(57.0, 38.0, s * 0.85).round() as u8;
                                c.set_fill_style(Rgba::rgb(cr, cg, cb));
                                fill_capsule(c, a.x, a.y, radii[i], b.x, b.y, radii[i + 1], i >= 7);
                            }
                            None => {
                                draw_pom(c);
                            }
                        }
                    }
                };

                match pass {
                    AccPass::Outline => {
                        // Exact silhouette outline using smooth convex capsules (zero bowtie / zero extra brim ring!)
                        if let Some(sc) = sticker_col {
                            ctx.set_fill_style(sc);
                            for i in 0..CONE_N {
                                let a = spine[i];
                                let b = spine[i + 1];
                                fill_capsule(
                                    ctx,
                                    a.x,
                                    a.y,
                                    radii[i] + OUTLINE,
                                    b.x,
                                    b.y,
                                    radii[i + 1] + OUTLINE,
                                    i >= 7,
                                );
                            }
                            ctx.begin_path();
                            ctx.arc(q_tip.x, q_tip.y, pom_r + OUTLINE, 0.0, TAU);
                            ctx.fill();

                            for &(pt, pr) in back_puffs.iter().chain(front_puffs.iter()) {
                                ctx.begin_path();
                                ctx.arc(pt.x, pt.y, pr + OUTLINE, 0.0, TAU);
                                ctx.fill();
                            }
                        }
                    }
                    AccPass::BehindHead => {
                        // Far-side fur cuff puffs ALWAYS render behind the skull so they NEVER poke through the forehead!
                        if !back_puffs.is_empty() {
                            ctx.set_fill_style(Rgba::from_hex(0xD4D4C8));
                            for &(pt, pr) in &back_puffs {
                                ctx.begin_path();
                                ctx.arc(pt.x + sh_x * 0.7, pt.y + sh_y * 0.7, pr, 0.0, TAU);
                                ctx.fill();
                            }
                            ctx.set_fill_style(Rgba::from_hex(0xF3F3EE));
                            for &(pt, pr) in &back_puffs {
                                ctx.begin_path();
                                ctx.arc(pt.x, pt.y, pr, 0.0, TAU);
                                ctx.fill();
                            }
                        }
                        if !cone_in_front {
                            draw_crown_cap(ctx);
                            draw_cone_3d(ctx, !pom_in_front);
                        } else if !pom_in_front {
                            draw_pom(ctx);
                        }
                    }
                    AccPass::Front => {
                        let mut u_min = q_tip.x - pom_r - 2.0;
                        let mut u_max = q_tip.x + pom_r + 2.0;
                        let mut v_min = q_tip.y - pom_r - 2.0;
                        let mut v_max = q_tip.y + pom_r + 2.0;
                        for i in 0..=CONE_N {
                            let r = radii[i] + 2.0;
                            u_min = u_min.min(spine[i].x - r);
                            u_max = u_max.max(spine[i].x + r);
                            v_min = v_min.min(spine[i].y - r);
                            v_max = v_max.max(spine[i].y + r);
                        }
                        for &(pt, pr) in back_puffs.iter().chain(front_puffs.iter()) {
                            let r = pr + 2.5;
                            u_min = u_min.min(pt.x - r);
                            u_max = u_max.max(pt.x + r);
                            v_min = v_min.min(pt.y - r);
                            v_max = v_max.max(pt.y + r);
                        }

                        let [sx, ky, kx, sy, tx, ty] = ctx.current_transform();
                        let det = sx * sy - kx * ky;
                        let corners = [
                            (u_min, v_min),
                            (u_max, v_min),
                            (u_max, v_max),
                            (u_min, v_max),
                        ];
                        let mut px_min = f64::INFINITY;
                        let mut py_min = f64::INFINITY;
                        let mut px_max = f64::NEG_INFINITY;
                        let mut py_max = f64::NEG_INFINITY;
                        for (cu, cv) in corners {
                            let px = sx * cu + kx * cv + tx;
                            let py = ky * cu + sy * cv + ty;
                            px_min = px_min.min(px);
                            py_min = py_min.min(py);
                            px_max = px_max.max(px);
                            py_max = py_max.max(py);
                        }
                        let pw = ctx.width() as usize;
                        let ph = ctx.height() as usize;
                        let x0 = (px_min.floor() as isize).clamp(0, pw as isize) as usize;
                        let y0 = (py_min.floor() as isize).clamp(0, ph as isize) as usize;
                        let x1 = (px_max.ceil() as isize).clamp(0, pw as isize) as usize;
                        let y1 = (py_max.ceil() as isize).clamp(0, ph as isize) as usize;
                        let bw = x1.saturating_sub(x0);
                        let bh = y1.saturating_sub(y0);

                        let mut saved = Vec::new();
                        if bw > 0 && bh > 0 && det.abs() > 1e-8 {
                            ctx.copy_rect_rgba(x0, y0, bw, bh, &mut saved);
                        }

                        // Check if pom-pom droops in front of the front fur cuff (e.g. forward-facing bend)
                        let max_front_puff_d = front_puffs
                            .iter()
                            .map(|p| p.0.depth)
                            .fold(base_proj.depth, f64::max);
                        let pom_over_cuff = pom_in_front && q_tip.depth > max_front_puff_d + 2.0;

                        // 1. Red crown base (only when viewed clearly from crown/top side so underside never bleeds past cuff!)
                        //    + true 3D depth-sorted bent cone & pom-pom!
                        if cone_in_front {
                            if crown_facing >= 0.12 {
                                draw_crown_cap(ctx);
                            }
                            draw_cone_3d(ctx, pom_in_front && !pom_over_cuff);
                        }

                        // 3. Front plush white fur cuff (soft shadow underneath + bright overlapping puffs)
                        if !front_puffs.is_empty() {
                            let visible_front = |pt: ProjPt, pr: f64| -> bool {
                                if cone_in_front {
                                    true
                                } else {
                                    let sd = self.depth_at(pt.x, pt.y, skull_only_skip);
                                    sd < -1e8 || pt.depth + pr >= sd - 1.0
                                }
                            };
                            ctx.set_fill_style(Rgba::rgba(0, 0, 0, 0.14));
                            for &(pt, pr) in &front_puffs {
                                if visible_front(pt, pr)
                                    && self.depth_at(pt.x + sh_x * 1.8, pt.y + sh_y * 1.8, skull_only_skip) > -1e8
                                {
                                    ctx.begin_path();
                                    ctx.arc(pt.x + sh_x * 1.5, pt.y + sh_y * 1.5, pr * 0.94, 0.0, TAU);
                                    ctx.fill();
                                }
                            }
                            ctx.set_fill_style(Rgba::from_hex(0xD4D4C8));
                            for &(pt, pr) in &front_puffs {
                                if visible_front(pt, pr) {
                                    ctx.begin_path();
                                    ctx.arc(pt.x + sh_x * 0.85, pt.y + sh_y * 0.85, pr, 0.0, TAU);
                                    ctx.fill();
                                }
                            }
                            ctx.set_fill_style(Rgba::from_hex(0xFBFBF8));
                            for &(pt, pr) in &front_puffs {
                                if visible_front(pt, pr) {
                                    ctx.begin_path();
                                    ctx.arc(pt.x, pt.y, pr, 0.0, TAU);
                                    ctx.fill();
                                }
                            }
                        }

                        // 4. Pom-pom if it hangs in front of the front fur cuff (or if cone is behind head)
                        if pom_over_cuff || (!cone_in_front && pom_in_front) {
                            draw_pom(ctx);
                        }

                        // Pixel-exact 3D Z-buffer restore for foreground ears, tail, arms, legs & body!
                        if bw > 0 && bh > 0 && !saved.is_empty() && det.abs() > 1e-8 {
                            let inv_det = 1.0 / det;
                            let skip_skull = 1u32 << PART_SKULL;
                            let mut mask = vec![0u8; bw * bh];
                            for ly in 0..bh {
                                let py = (y0 + ly) as f64 + 0.5;
                                for lx in 0..bw {
                                    let px = (x0 + lx) as f64 + 0.5;
                                    let dx = px - tx;
                                    let dy = py - ty;
                                    let u = (sy * dx - kx * dy) * inv_det;
                                    let v = (-ky * dx + sx * dy) * inv_det;

                                    let occ = self.depth_at(u, v, skip_skull);
                                    if occ < -1e8 {
                                        continue;
                                    }

                                    let mut hat_d = -1e9_f64;
                                    if cone_in_front {
                                        for i in 0..CONE_N {
                                            let a = spine[i];
                                            let b = spine[i + 1];
                                            let vx = b.x - a.x;
                                            let vy = b.y - a.y;
                                            let l2 = vx * vx + vy * vy;
                                            let t = if l2 > 1e-8 {
                                                (((u - a.x) * vx + (v - a.y) * vy) / l2)
                                                    .clamp(0.0, 1.0)
                                            } else {
                                                0.0
                                            };
                                            let qx = a.x + vx * t;
                                            let qy = a.y + vy * t;
                                            let rad = radii[i] + (radii[i + 1] - radii[i]) * t;
                                            let d2 = (u - qx) * (u - qx) + (v - qy) * (v - qy);
                                            if d2 <= (rad + 1.2) * (rad + 1.2) {
                                                let cd = a.depth + (b.depth - a.depth) * t;
                                                let bulge = (rad * rad - d2).max(0.0).sqrt();
                                                hat_d = hat_d.max(cd + bulge);
                                            }
                                        }
                                        let mut best_b2 = f64::INFINITY;
                                        let mut brim_d = base_proj.depth;
                                        for pt in &brim {
                                            let d2 =
                                                (u - pt.x) * (u - pt.x) + (v - pt.y) * (v - pt.y);
                                            if d2 < best_b2 {
                                                best_b2 = d2;
                                                brim_d = pt.depth;
                                            }
                                        }
                                        if best_b2 <= (brim_rx * 0.95).powi(2) {
                                            hat_d = hat_d.max(brim_d.max(base_proj.depth));
                                        }
                                    }
                                    for &(pt, pr) in &front_puffs {
                                        let d2 = (u - pt.x) * (u - pt.x) + (v - pt.y) * (v - pt.y);
                                        if d2 <= (pr + 1.4) * (pr + 1.4) {
                                            let bulge = (pr * pr - d2).max(0.0).sqrt();
                                            hat_d = hat_d.max(pt.depth + bulge);
                                        }
                                    }
                                    if pom_in_front {
                                        let d2 = (u - q_tip.x) * (u - q_tip.x)
                                            + (v - q_tip.y) * (v - q_tip.y);
                                        if d2 <= (pom_r + 1.5) * (pom_r + 1.5) {
                                            let bulge = (pom_r * pom_r - d2).max(0.0).sqrt();
                                            hat_d = hat_d.max(q_tip.depth + bulge);
                                        }
                                    }

                                    if hat_d > -1e8 && occ > hat_d + 0.35 {
                                        let m = smooth(occ - hat_d, 0.35, 1.55);
                                        mask[ly * bw + lx] =
                                            (m * 255.0).round().clamp(0.0, 255.0) as u8;
                                    }
                                }
                            }
                            ctx.blend_saved_rect_with_mask(x0, y0, bw, bh, &saved, &mask);
                        }
                    }
                }
            }
        }
        ctx.restore();
    }

    pub fn draw(&mut self, ctx: &mut Canvas2d, pose: &Pose, opts: DrawOpts) -> Skeleton {
        let prof = opts.character.profile();
        let sticker_col = opts.outline_style.resolve_hex().map(Rgba::from_hex);
        let scale = if opts.scale > 0.0 { opts.scale } else { 1.0 };
        let sk = solve(pose, opts.character, opts.hat_sway);

        ctx.save();
        ctx.translate(opts.x, opts.y);
        ctx.scale(scale, scale);

        let px = ctx.transform_scale();
        let hi = px > 3.0;
        let step = if hi { 1 } else { 2 };

        self.build(&sk, pose, &prof, hi);
        self.supports(step);
        self.skin(px, step);

        if opts.shadow {
            self.draw_shadow(ctx, &sk, pose);
        }

        // Back FX (translucent anime dust clouds behind running feet)
        if opts.fx {
            draw_fx_back(ctx, pose, &sk, sticker_col);
        }

        let bell_style = opts.bell_style.sanitize_for(opts.character);
        let accessory = opts.accessory.sanitize_for(opts.character);

        // Sticker Outline pass (Body + Wings + Accessory)
        if opts.outline {
            if let Some(sc) = sticker_col {
                if opts.wings.is_enabled() {
                    self.draw_wings(ctx, &sk, pose, &prof, opts.wings, Some(sc), WingPass::Outline);
                }
                ctx.set_fill_style(sc);
                let out_loops = Self::trace_buf(
                    &self.sum,
                    &mut self.link,
                    &mut self.trace_tmp,
                    self.gw,
                    self.gh,
                    self.gx,
                    self.gy,
                    self.gs,
                    OUTLINE as f32,
                    5,
                    None,
                );
                Self::curves(ctx, &out_loops);
                ctx.fill();
                self.draw_collar_bell(ctx, &sk, &prof, bell_style, opts.hat_sway, Some(sc), true);
                self.draw_accessory(
                    ctx,
                    &sk,
                    &prof,
                    accessory,
                    opts.hat_sway,
                    Some(sc),
                    AccPass::Outline,
                );
            }
        }

        // Back wings & behind-head accessory brim
        if opts.wings.is_enabled() {
            self.draw_wings(ctx, &sk, pose, &prof, opts.wings, sticker_col, WingPass::Behind);
        }
        self.draw_accessory(
            ctx,
            &sk,
            &prof,
            accessory,
            opts.hat_sway,
            sticker_col,
            AccPass::BehindHead,
        );

        // Main smooth opaque metaball body fill
        ctx.set_fill_style(Rgba::from_hex(prof.fur_hex));
        let fur_loops = Self::trace_buf(
            &self.sum,
            &mut self.link,
            &mut self.trace_tmp,
            self.gw,
            self.gh,
            self.gx,
            self.gy,
            self.gs,
            0.0,
            1,
            None,
        );
        Self::curves(ctx, &fur_loops);
        ctx.fill();

        // Inner ear 3D details & fold-crease, face, crisp 3D depth rims, body-clipped collar, front wings, accessory
        self.draw_ear_details(ctx, &sk, &prof, &fur_loops);
        self.draw_face(ctx, &sk, pose, &prof, accessory);
        if opts.rim {
            self.draw_rims(ctx, px, &prof);
        }
        self.draw_collar(ctx, &sk, &prof, &fur_loops);
        self.draw_collar_bell(ctx, &sk, &prof, bell_style, opts.hat_sway, sticker_col, false);
        if opts.wings.is_enabled() {
            self.draw_wings(ctx, &sk, pose, &prof, opts.wings, sticker_col, WingPass::Front);
        }
        self.draw_accessory(
            ctx,
            &sk,
            &prof,
            accessory,
            opts.hat_sway,
            sticker_col,
            AccPass::Front,
        );

        // Front FX (ZZZ, Hearts, Stars, Motion Lines, Yawn arcs, Speech bubble)
        if opts.fx {
            draw_fx_front(ctx, pose, &sk, opts.character, sticker_col);
        }

        ctx.restore();
        sk
    }

    /// True per-pixel 3D Z-buffer occlusion against a held/under-buddy sphere ball:
    /// cleanly hides any part of the character's torso/legs/head/wings/shadow that sits BEHIND
    /// the 3D ball surface while keeping outstretched hands resting ON TOP of the ball 100% visible!
    pub fn occlude_by_ball(
        &self,
        ctx: &mut Canvas2d,
        sk: &Skeleton,
        opts: DrawOpts,
        ball: BallOccluder,
    ) {
        let scale = if opts.scale > 0.0 { opts.scale } else { 1.0 };
        let bc = v3(ball.center_rig[0], ball.center_rig[1], ball.center_rig[2]);
        let bp = project(bc);
        let r_sph = ball.r_rig.max(1.0);
        let r_tot = r_sph + ball.outline_rig.max(0.0);

        let w = ctx.pixmap.width() as i32;
        let h = ctx.pixmap.height() as i32;
        let cx_px = opts.x + bp.x * scale;
        let cy_px = opts.y + bp.y * scale;
        let r_px = r_tot * scale + 2.0;

        let x0 = ((cx_px - r_px).floor() as i32).max(0);
        let y0 = ((cy_px - r_px).floor() as i32).max(0);
        let x1 = ((cx_px + r_px).ceil() as i32).min(w - 1);
        let y1 = ((cy_px + r_px).ceil() as i32).min(h - 1);
        if x0 > x1 || y0 > y1 {
            return;
        }

        let wing_caps = if opts.wings.is_enabled() {
            let wl0 = project(sk.wing_l_root);
            let wl1 = project(sk.wing_l_tip);
            let wr0 = project(sk.wing_r_root);
            let wr1 = project(sk.wing_r_tip);
            Some([
                (wl0.x, wl0.y, wl1.x, wl1.y, (wl0.depth + wl1.depth) * 0.5),
                (wr0.x, wr0.y, wr1.x, wr1.y, (wr0.depth + wr1.depth) * 0.5),
            ])
        } else {
            None
        };

        let seg_dist = |px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64| -> f64 {
            let dx = bx - ax;
            let dy = by - ay;
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 1e-6 {
                (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (px - (ax + dx * t)).hypot(py - (ay + dy * t))
        };

        let inv_scale = 1.0 / scale;
        let r_sph2 = r_sph * r_sph;
        let pad_outline = OUTLINE + 2.4;
        let data = ctx.pixmap.data_mut();

        for py in y0..=y1 {
            let v = (py as f64 + 0.5 - opts.y) * inv_scale;
            let dv = v - bp.y;
            let row_off = (py as usize) * (w as usize) * 4;
            for px in x0..=x1 {
                let idx = row_off + (px as usize) * 4;
                if data[idx + 3] == 0 {
                    continue;
                }
                let u = (px as f64 + 0.5 - opts.x) * inv_scale;
                let du = u - bp.x;
                let d2 = du * du + dv * dv;
                let d = d2.sqrt();
                if d > r_tot + inv_scale {
                    continue;
                }

                let ball_w = if d2 < r_sph2 {
                    bp.depth + (r_sph2 - d2).sqrt()
                } else {
                    bp.depth
                };

                let mut best_in = -1e9_f64;
                let mut best_near = -1e9_f64;
                for i in 0..self.n {
                    let x = u - self.cu[i];
                    let y = v - self.cv[i];
                    let dist2 = x * x + y * y;
                    let lim = self.rad[i] + pad_outline;
                    if dist2 > lim * lim {
                        continue;
                    }
                    let part = self.part[i] as usize;
                    let bias = if part == PART_ARML || part == PART_ARMR {
                        4.2
                    } else {
                        0.0
                    };
                    if dist2 <= self.r2[i] {
                        let m = 1.0
                            - (x * x * self.ia[i] + 2.0 * x * y * self.ib[i] + y * y * self.ic[i]);
                        if m > 0.0 {
                            let ww = self.cw[i]
                                + self.gu[i] * x
                                + self.gv[i] * y
                                + (m * self.sg[i]).sqrt()
                                + bias;
                            if ww > best_in {
                                best_in = ww;
                            }
                        }
                    }
                    if best_in <= -1e8 {
                        let ww = self.cw[i] + self.gu[i] * x + self.gv[i] * y + bias;
                        if ww > best_near {
                            best_near = ww;
                        }
                    }
                }

                let buddy_w = if best_in > -1e8 {
                    best_in
                } else {
                    let mut fallback = best_near;
                    if let Some(caps) = wing_caps {
                        for &(ax, ay, bx, by, wd) in &caps {
                            if seg_dist(u, v, ax, ay, bx, by) <= 13.5 && wd > fallback {
                                fallback = wd;
                            }
                        }
                    }
                    if fallback > -1e8 {
                        fallback
                    } else {
                        project(v3(u, 0.0, 0.0)).depth
                    }
                };

                let edge = smooth(r_tot + 0.65 * inv_scale - d, 0.0, 1.3 * inv_scale);
                let front = smooth(ball_w - buddy_w, -0.35, 0.65);
                let keep = (1.0 - edge * front).clamp(0.0, 1.0);
                if keep < 0.999 {
                    if keep <= 0.002 {
                        data[idx] = 0;
                        data[idx + 1] = 0;
                        data[idx + 2] = 0;
                        data[idx + 3] = 0;
                    } else {
                        data[idx] = (data[idx] as f64 * keep).round() as u8;
                        data[idx + 1] = (data[idx + 1] as f64 * keep).round() as u8;
                        data[idx + 2] = (data[idx + 2] as f64 * keep).round() as u8;
                        data[idx + 3] = (data[idx + 3] as f64 * keep).round() as u8;
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BallOccluder {
    pub center_rig: [f64; 3],
    pub r_rig: f64,
    pub outline_rig: f64,
}

#[derive(Clone, Copy)]
struct DecalPt {
    u: f64,
    v: f64,
    f: f64,
    ok: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WingPass {
    Outline,
    Behind,
    Front,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AccPass {
    Outline,
    BehindHead,
    Front,
}

/// Soft translucent anime-style dust puffs behind running feet.
fn draw_fx_back(ctx: &mut Canvas2d, pose: &Pose, sk: &Skeleton, _sticker_col: Option<Rgba>) {
    let dust = pose.fx.dust.clamp(0.0, 1.0);
    if dust <= 0.02 {
        return;
    }
    let back_dir = v3(-sk.torso_axes.z.x, 0.0, -sk.torso_axes.z.z);
    let bd = nrm(back_dir, v3(-1.0, 0.0, 0.0));
    let side_dir = v3(-bd.z, 0.0, bd.x);
    let foot_mid = lerp_v(sk.leg_l.foot, sk.leg_r.foot, 0.5);

    ctx.save();
    for i in 0..4 {
        let u = (pose.fx.phase * 2.2 + i as f64 * 0.25).rem_euclid(1.0);
        let alpha = dust * (1.0 - smooth(u, 0.40, 1.0)) * smooth(u, 0.0, 0.14);
        if alpha < 0.02 {
            continue;
        }
        let dist = 10.0 + u * 34.0;
        let lat = ((i as f64 * 2.1).sin()) * (4.0 + u * 5.0);
        let lift = 2.0 + u * 11.0;
        let p3 = v3(
            foot_mid.x + bd.x * dist + side_dir.x * lat,
            pose.root.y + lift,
            foot_mid.z + bd.z * dist + side_dir.z * lat,
        );
        let q = project(p3);
        let r = mix(4.2, 10.6, smooth(u, 0.0, 0.72));

        let lobes = [
            (0.0, 0.0, r),
            (-r * 0.58, r * 0.18, r * 0.68),
            (r * 0.54, r * 0.16, r * 0.64),
        ];
        // Soft airy translucent cloud puffs (noticeably softer and more transparent than the solid character!)
        ctx.set_global_alpha(alpha * 0.36);
        ctx.set_fill_style(Rgba::from_hex(0xFAF7F2));
        for &(ox, oy, rr) in &lobes {
            ctx.begin_path();
            ctx.arc(q.x + ox, q.y + oy, rr, 0.0, TAU);
            ctx.fill();
        }
        ctx.set_global_alpha(alpha * 0.24);
        ctx.set_stroke_style(Rgba::rgba(190, 185, 176, 0.75));
        ctx.set_line_width(1.1);
        ctx.begin_path();
        ctx.arc(q.x, q.y + r * 0.12, r * 0.78, 0.15 * PI, 0.85 * PI);
        ctx.stroke();
    }
    ctx.restore();
}

fn draw_fx_front(
    ctx: &mut Canvas2d,
    pose: &Pose,
    sk: &Skeleton,
    ch: CharacterId,
    sticker_col: Option<Rgba>,
) {
    let f = pose.fx;
    let base = ctx.global_alpha();
    ctx.save();
    ctx.set_round_caps_joins();

    // 1. ZZZ (floating softly above sleeping character — bright glow over darkness aura!)
    if f.zzz > 0.01 {
        let hq = project(sk.hp(12.0, 20.0, 0.0));
        for i in 0..3 {
            let u = (f.phase + i as f64 / 3.0).rem_euclid(1.0);
            let a = f.zzz * smooth(u, 0.0, 0.15) * (1.0 - smooth(u, 0.72, 1.0));
            if a < 0.01 {
                continue;
            }
            let x = hq.x + 8.0 + u * 20.0 + (u * 5.0 + i as f64).sin() * 3.5;
            let y = hq.y - 6.0 - u * 34.0;
            let s = mix(5.0, 10.0, u);
            ctx.set_global_alpha(base * a);
            let draw_z = |c: &mut Canvas2d| {
                c.begin_path();
                c.move_to(x - s * 0.45, y - s * 0.5);
                c.line_to(x + s * 0.45, y - s * 0.5);
                c.line_to(x - s * 0.45, y + s * 0.5);
                c.line_to(x + s * 0.45, y + s * 0.5);
            };
            if let Some(sc) = sticker_col {
                ctx.set_stroke_style(sc);
                ctx.set_line_width(4.4);
                draw_z(ctx);
                ctx.stroke();
            }
            ctx.set_stroke_style(Rgba::from_hex(0x2B2F3A));
            ctx.set_line_width(2.0);
            draw_z(ctx);
            ctx.stroke();
        }
    }

    // 2. Hearts (Shake Gently)
    if f.hearts > 0.01 {
        let hq = project(sk.hp(0.0, 24.0, 0.0));
        let side = [-16.0, 16.0, -5.0];
        for i in 0..3 {
            let u = (f.phase * 1.4 + i as f64 / 3.0).rem_euclid(1.0);
            let a = f.hearts * smooth(u, 0.0, 0.12) * (1.0 - smooth(u, 0.68, 1.0));
            if a < 0.01 {
                continue;
            }
            let x = hq.x + side[i] + (u * 5.0 + i as f64).sin() * 3.5;
            let y = hq.y - 6.0 - u * 32.0;
            let s = mix(5.0, 7.8, smooth(u, 0.0, 0.35));
            ctx.set_global_alpha(base * a);
            let heart = |c: &mut Canvas2d| {
                c.begin_path();
                c.move_to(x, y + s * 0.55);
                c.bezier_curve_to(x - s, y, x - s, y - s * 0.85, x, y - s * 0.25);
                c.bezier_curve_to(x + s, y - s * 0.85, x + s, y, x, y + s * 0.55);
                c.close_path();
            };
            if let Some(sc) = sticker_col {
                ctx.set_stroke_style(sc);
                ctx.set_line_width(3.4);
                heart(ctx);
                ctx.stroke();
            }
            ctx.set_fill_style(Rgba::from_hex(0xF07A8C));
            heart(ctx);
            ctx.fill();
        }
    }

    // 3. Dizzy Stars (Shake Hardly)
    if f.stars > 0.01 {
        let hc = sk.hp(0.0, 10.0, 0.0);
        for i in 0..4 {
            let ang = f.phase * TAU * 1.1 + (i as f64 / 4.0) * TAU;
            let p3 = v3(hc.x + ang.cos() * 22.0, hc.y + 30.0, hc.z + ang.sin() * 13.0);
            let q = project(p3);
            ctx.set_global_alpha(base * f.stars);
            let r = 4.6;
            let star = |c: &mut Canvas2d| {
                c.begin_path();
                for k in 0..10 {
                    let a = (k as f64 / 10.0) * TAU - PI * 0.5;
                    let rr = if k % 2 == 0 { r } else { r * 0.45 };
                    if k == 0 {
                        c.move_to(q.x + a.cos() * rr, q.y + a.sin() * rr);
                    } else {
                        c.line_to(q.x + a.cos() * rr, q.y + a.sin() * rr);
                    }
                }
                c.close_path();
            };
            if let Some(sc) = sticker_col {
                ctx.set_stroke_style(sc);
                ctx.set_line_width(3.0);
                star(ctx);
                ctx.stroke();
            }
            ctx.set_fill_style(COL_AMBER);
            star(ctx);
            ctx.fill();
        }
    }

    // 4. Motion Lines (3-layer curved grey arcs)
    if f.purr > 0.01 {
        let bc = project(sk.mid);
        let al = base * f.purr * 0.85;
        ctx.set_global_alpha(al);
        for side in [-1.0_f64, 1.0_f64] {
            for k in 0..3 {
                let rad = 26.0 + k as f64 * 5.0;
                ctx.set_stroke_style(COL_GREY);
                ctx.set_line_width(1.7);
                ctx.begin_path();
                if side > 0.0 {
                    ctx.arc(bc.x, bc.y, rad, -0.36, 0.36);
                } else {
                    ctx.arc(bc.x, bc.y, rad, PI - 0.36, PI + 0.36);
                }
                ctx.stroke();
            }
        }
    }

    // 5. Soft Yawn sparkle/breath arcs during Stretching!
    if f.yawn > 0.02 {
        let mq = project(sk.hp(0.0, -5.0, 22.0));
        ctx.set_global_alpha(base * f.yawn * 0.8);
        for k in 0..3 {
            let r = 8.0 + k as f64 * 4.5 + (f.phase * 4.0).sin() * 1.2;
            ctx.set_stroke_style(Rgba::from_hex(0xA4B5D0));
            ctx.set_line_width(1.6);
            ctx.begin_path();
            ctx.arc(mq.x + 6.0, mq.y, r, -0.45, 0.45);
            ctx.stroke();
        }
    }

    // 7. Speech bubble ("&*%$♡!") with crisp uniform-size vector glyphs
    if f.meow > 0.02 {
        let (loud_w, soft_w) = ch.bubble_words();
        let word = if f.loud > 0.5 { loud_w } else { soft_w };
        let chars: Vec<char> = word.chars().collect();
        let hq = project(sk.hp(14.0, 26.0, 0.0));
        ctx.set_global_alpha(base * f.meow.clamp(0.0, 1.0));
        let cw = 5.6;
        let ch_h = 7.6;
        let gap = 2.2;
        let glyph_w = |cc: char| -> f64 {
            if cc == '!' { 2.4 } else { cw }
        };
        let total_w: f64 = chars.iter().map(|&cc| glyph_w(cc)).sum::<f64>()
            + (chars.len().saturating_sub(1)) as f64 * gap;
        let bw = total_w + 20.0;
        let bh = 21.0;
        let bx = hq.x - 6.0;
        let by = hq.y - 16.0;
        let draw_bub = |c: &mut Canvas2d| {
            c.begin_path();
            c.ellipse(bx + bw * 0.5, by, bw * 0.5, bh * 0.55, 0.0, TAU);
        };
        if let Some(sc) = sticker_col {
            ctx.set_stroke_style(sc);
            ctx.set_line_width(4.0);
            draw_bub(ctx);
            ctx.stroke();
        }
        ctx.set_fill_style(Rgba::from_hex(0xFFFDF8));
        draw_bub(ctx);
        ctx.fill();
        ctx.set_stroke_style(COL_INK);
        ctx.set_line_width(1.6);
        draw_bub(ctx);
        ctx.stroke();

        // Draw crisp, strictly uniform-height black vector glyphs centered cleanly inside the speech pill
        let mut cursor_x = bx + (bw - total_w) * 0.5;
        let y0 = by - ch_h * 0.5;
        ctx.set_line_width(1.44);
        ctx.set_stroke_style(COL_INK);
        for &cc in &chars {
            let gw = glyph_w(cc);
            let x = cursor_x;
            cursor_x += gw + gap;
            ctx.begin_path();
            match cc {
                '&' => {
                    // Clean uniform-height ampersand
                    ctx.move_to(x + cw * 0.92, y0 + ch_h * 0.96);
                    ctx.line_to(x + cw * 0.22, y0 + ch_h * 0.34);
                    ctx.quadratic_curve_to(
                        x + cw * 0.14,
                        y0 + ch_h * 0.04,
                        x + cw * 0.44,
                        y0 + ch_h * 0.04,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.72,
                        y0 + ch_h * 0.04,
                        x + cw * 0.68,
                        y0 + ch_h * 0.28,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.62,
                        y0 + ch_h * 0.44,
                        x + cw * 0.14,
                        y0 + ch_h * 0.64,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.02,
                        y0 + ch_h * 0.96,
                        x + cw * 0.44,
                        y0 + ch_h * 0.96,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.76,
                        y0 + ch_h * 0.96,
                        x + cw * 0.94,
                        y0 + ch_h * 0.54,
                    );
                }
                '*' => {
                    // Full-height 6-point asterisk matching exact `ch_h`
                    let mx = x + cw * 0.5;
                    let my = y0 + ch_h * 0.5;
                    let rx = cw * 0.44;
                    let ry = ch_h * 0.44;
                    ctx.move_to(mx, y0 + ch_h * 0.04);
                    ctx.line_to(mx, y0 + ch_h * 0.96);
                    ctx.move_to(mx - rx, my - ry * 0.55);
                    ctx.line_to(mx + rx, my + ry * 0.55);
                    ctx.move_to(mx + rx, my - ry * 0.55);
                    ctx.line_to(mx - rx, my + ry * 0.55);
                }
                '%' => {
                    // Uniform-height percent sign
                    ctx.move_to(x + cw * 0.86, y0 + ch_h * 0.06);
                    ctx.line_to(x + cw * 0.14, y0 + ch_h * 0.94);
                    ctx.stroke();
                    ctx.begin_path();
                    ctx.ellipse(
                        x + cw * 0.24,
                        y0 + ch_h * 0.22,
                        cw * 0.18,
                        ch_h * 0.16,
                        0.0,
                        TAU,
                    );
                    ctx.stroke();
                    ctx.begin_path();
                    ctx.ellipse(
                        x + cw * 0.76,
                        y0 + ch_h * 0.78,
                        cw * 0.18,
                        ch_h * 0.16,
                        0.0,
                        TAU,
                    );
                }
                '$' => {
                    // Uniform-height dollar sign (S curve + full vertical bar)
                    ctx.move_to(x + cw * 0.84, y0 + ch_h * 0.24);
                    ctx.quadratic_curve_to(
                        x + cw * 0.80,
                        y0 + ch_h * 0.10,
                        x + cw * 0.50,
                        y0 + ch_h * 0.10,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.14,
                        y0 + ch_h * 0.10,
                        x + cw * 0.16,
                        y0 + ch_h * 0.30,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.18,
                        y0 + ch_h * 0.48,
                        x + cw * 0.50,
                        y0 + ch_h * 0.50,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.86,
                        y0 + ch_h * 0.52,
                        x + cw * 0.84,
                        y0 + ch_h * 0.72,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.82,
                        y0 + ch_h * 0.90,
                        x + cw * 0.50,
                        y0 + ch_h * 0.90,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.18,
                        y0 + ch_h * 0.90,
                        x + cw * 0.14,
                        y0 + ch_h * 0.76,
                    );
                    ctx.move_to(x + cw * 0.50, y0 + ch_h * 0.02);
                    ctx.line_to(x + cw * 0.50, y0 + ch_h * 0.98);
                }
                '♡' => {
                    // Uniform-height outlined heart matching exact `ch_h`
                    let mx = x + cw * 0.5;
                    ctx.move_to(mx, y0 + ch_h * 0.94);
                    ctx.bezier_curve_to(
                        x - cw * 0.06,
                        y0 + ch_h * 0.62,
                        x - cw * 0.02,
                        y0 + ch_h * 0.06,
                        x + cw * 0.28,
                        y0 + ch_h * 0.08,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.46,
                        y0 + ch_h * 0.10,
                        mx,
                        y0 + ch_h * 0.30,
                    );
                    ctx.quadratic_curve_to(
                        x + cw * 0.54,
                        y0 + ch_h * 0.10,
                        x + cw * 0.72,
                        y0 + ch_h * 0.08,
                    );
                    ctx.bezier_curve_to(
                        x + cw * 1.02,
                        y0 + ch_h * 0.06,
                        x + cw * 1.06,
                        y0 + ch_h * 0.62,
                        mx,
                        y0 + ch_h * 0.94,
                    );
                    ctx.close_path();
                }
                '!' => {
                    // Uniform-height exclamation mark centered inside its proportional glyph width
                    let mx = x + gw * 0.50;
                    ctx.move_to(mx, y0 + ch_h * 0.04);
                    ctx.line_to(mx, y0 + ch_h * 0.66);
                    ctx.move_to(mx, y0 + ch_h * 0.88);
                    ctx.line_to(mx, y0 + ch_h * 0.96);
                }
                _ => {}
            }
            ctx.stroke();
        }
    }

    ctx.restore();
}

#[derive(Clone, Copy, Debug)]
pub struct BoneHandle {
    pub id: &'static str,
    pub label: &'static str,
    pub sx: f64,
    pub sy: f64,
    pub depth: f64,
    pub parent: Option<&'static str>,
    pub dx: [f64; 2],
    pub dy: [f64; 2],
    pub dz: [f64; 2],
}

/// Projects 10 draggable 3D bipedal bone handles (including character-specific Ear L/R tips!) for `CakeEditor`.
pub fn project_bone_handles(
    pose: &Pose,
    ch: CharacterId,
    cx: f64,
    cy: f64,
    scale: f64,
) -> Vec<BoneHandle> {
    let sk0 = solve(pose, ch, [0.0; 3]);
    let to_screen = |v: Vec3| -> (f64, f64, f64) {
        let q = project(v);
        (cx + q.x * scale, cy + q.y * scale, q.depth)
    };
    let sample_pos = |id: &str, p: &Pose| -> (f64, f64, f64) {
        let sk = solve(p, ch, [0.0; 3]);
        match id {
            "pelvis" => to_screen(sk.pelvis),
            "chest" => to_screen(sk.chest),
            "head" => to_screen(sk.head),
            "ear_l" => to_screen(sk.ear_l.tip),
            "ear_r" => to_screen(sk.ear_r.tip),
            "arm_l" => to_screen(sk.arm_l.hand),
            "arm_r" => to_screen(sk.arm_r.hand),
            "leg_l" => to_screen(sk.leg_l.foot),
            "leg_r" => to_screen(sk.leg_r.foot),
            "tail_tip" => to_screen(sk.tail[TAIL_N]),
            _ => (cx, cy, 0.0),
        }
    };
    let eps = 1.0_f64;
    let specs: [(&'static str, &'static str, Option<&'static str>, Vec3); 10] = [
        ("pelvis", "골반 (Pelvis)", None, sk0.pelvis),
        ("chest", "가슴 (Chest)", Some("pelvis"), sk0.chest),
        ("head", "머리 (Head)", Some("chest"), sk0.head),
        ("ear_l", "왼귀 (Ear L)", Some("head"), sk0.ear_l.tip),
        ("ear_r", "오른귀 (Ear R)", Some("head"), sk0.ear_r.tip),
        ("arm_l", "왼손 (Arm L)", Some("chest"), sk0.arm_l.hand),
        ("arm_r", "오른손 (Arm R)", Some("chest"), sk0.arm_r.hand),
        ("leg_l", "왼발 (Leg L)", Some("pelvis"), sk0.leg_l.foot),
        ("leg_r", "오른발 (Leg R)", Some("pelvis"), sk0.leg_r.foot),
        ("tail_tip", "꼬리 끝 (Tail)", Some("pelvis"), sk0.tail[TAIL_N]),
    ];

    let mut out = Vec::with_capacity(specs.len());
    for (id, label, parent, pt0) in specs {
        let (sx, sy, depth) = to_screen(pt0);
        let mut px = *pose;
        let mut py = *pose;
        let mut pz = *pose;
        match id {
            "pelvis" => {
                px.pelvis.x += eps;
                py.pelvis.y += eps;
                pz.pelvis.z += eps;
            }
            "chest" => {
                px.chest.x += eps;
                py.chest.y += eps;
                pz.chest.z += eps;
            }
            "head" => {
                px.head.x += eps;
                py.head.y += eps;
                pz.head.z += eps;
            }
            "ear_l" => {
                px.ear_l.splay += 0.12;
                py.ear_l.pitch += 0.12;
            }
            "ear_r" => {
                px.ear_r.splay += 0.12;
                py.ear_r.pitch += 0.12;
            }
            "arm_l" => {
                px.arm_l.x += eps;
                py.arm_l.y += eps;
                pz.arm_l.z += eps;
            }
            "arm_r" => {
                px.arm_r.x += eps;
                py.arm_r.y += eps;
                pz.arm_r.z += eps;
            }
            "leg_l" => {
                px.leg_l.x += eps;
                py.leg_l.y += eps;
                pz.leg_l.z += eps;
            }
            "leg_r" => {
                px.leg_r.x += eps;
                py.leg_r.y += eps;
                pz.leg_r.z += eps;
            }
            "tail_tip" => {
                px.tail.side += 0.08;
                py.tail.lift += 0.08;
                pz.tail.curl_up += 0.08;
            }
            _ => {}
        }
        let (ax, ay, _) = sample_pos(id, &px);
        let (bx, by, _) = sample_pos(id, &py);
        let (cx2, cy2, _) = sample_pos(id, &pz);
        out.push(BoneHandle {
            id,
            label,
            sx,
            sy,
            depth,
            parent,
            dx: [ax - sx, ay - sy],
            dy: [bx - sx, by - sy],
            dz: [cx2 - sx, cy2 - sy],
        });
    }
    out
}

/// Renders a face-only circular avatar icon for Windows tray and PE EXE `.ico` generation.
pub fn render_avatar_canvas(
    rig: &mut BipedRig,
    ch: CharacterId,
    outline_style: OutlineStyle,
    sz: u32,
) -> Canvas2d {
    let sz = sz.max(16);
    let k = sz as f64 / 32.0;
    let mut cv = Canvas2d::new(sz, sz);
    cv.clear();
    cv.save();
    cv.begin_path();
    cv.arc(16.0 * k, 16.0 * k, 15.2 * k, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(ch.tray_bg_hex()));
    cv.fill();
    cv.clip();

    let mut pose = crate::pose::rest();
    pose.root.yaw = -0.18;
    let (ix, iy, iscale) = match ch {
        CharacterId::Gaetteok | CharacterId::GaetteokBlueBell => (16.2, 34.5, 0.42),
        CharacterId::GaetteokChubby => (16.2, 34.0, 0.39),
        CharacterId::Doknyang => (16.2, 37.5, 0.42),
    };
    rig.draw(
        &mut cv,
        &pose,
        DrawOpts {
            x: ix * k,
            y: iy * k,
            scale: iscale * k,
            character: ch,
            wings: WingStyle::None,
            shadow: false,
            outline: true,
            rim: true,
            fx: false,
            view: None,
            accessory: Accessory::None,
            hat_sway: [0.0; 3],
            outline_style,
            bell_style: ch.profile().collar_bell,
        },
    );
    cv.restore();
    cv
}

/// Builds a multi-resolution Windows `.ico` (16/32/48/256px PNG-encoded frames) from `BipedRig`.
#[cfg(feature = "dev-audit")]
pub fn build_character_ico(ch: CharacterId) -> Result<Vec<u8>, String> {
    let sizes: [u32; 4] = [16, 32, 48, 256];
    let mut rig = BipedRig::new();
    let mut pngs: Vec<Vec<u8>> = Vec::with_capacity(sizes.len());
    for &sz in &sizes {
        let cv = render_avatar_canvas(&mut rig, ch, OutlineStyle::White, sz);
        let bytes = cv
            .pixmap
            .encode_png()
            .map_err(|e| format!("PNG encode {sz}px failed: {e}"))?;
        pngs.push(bytes);
    }
    let count = sizes.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (sizes.len() as u32) * 16;
    for (&sz, png) in sizes.iter().zip(pngs.iter()) {
        let dim = if sz >= 256 { 0u8 } else { sz as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in pngs {
        out.extend_from_slice(&png);
    }
    Ok(out)
}
