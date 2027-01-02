use std::collections::VecDeque;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::anim_store::{BranchRules, CustomAnimPack};
use crate::clips::{
    BuddyClips, ClipId, FLY_STRIDE, HERO, HIT_TIME, MEOW_DOWN, MEOW_UP, RUN_STRIDE, TOY_KICK_HIT,
    WALK_STRIDE,
};
use crate::pose::{wrap, BLEND_ANGULAR, BLEND_CHANNELS, FootId, Pose};
use crate::rig::ELEVATION;
use crate::yarn::MonitorRect;

/// Screen-space vertical offset (at `scale = 1.0`) from the character's ground anchor `(x, y)` up to
/// the geometric center of its body (`chest / torso center`), so clamping body center inside monitor
/// bounds lets half of the character peek naturally over outer edges without leaving the screen!
pub const BODY_CENTER_Y_OFFSET: f64 = 31.5;

// Exact CatCursor movement, standoff, and pre-Idle sidestepping (Stroll) constants
const TOW: f64 = 0.026;
const TOW_MAX: f64 = 34.0;
const BACK_SPEED: f64 = 200.0;
const BACK_LAG: f64 = 0.06;
const LEAD_MIN: f64 = 0.045;
const LEAD_MAX: f64 = 0.115;
const LOOK_AHEAD: f64 = 0.12;
const TURN_WN: f64 = 21.0;
const TURN_MAX: f64 = 17.0;
const DASH_TIME: f64 = 0.30;
const JUMP_PX: f64 = 150.0;
const D_REACH: f64 = 41.8; // Exact CatCursor standoff: REACH_Z (40.0) + 1.8 rig units
const TOY_PUSH_REACH: f64 = 34.0; // Compact ball-push standoff: head stays clear of ball while ToyPush arms match DragPush!

const WALK_ON: f64 = 20.0;
const WALK_OFF: f64 = 9.0;
const RUN_ON: f64 = 185.0;
const RUN_OFF: f64 = 130.0;
const STEP_AT: f64 = 9.0;
const STEP_MAX: f64 = 17.0;
const SETTLE_AT: f64 = 2.2;

const FACE_AFTER: f64 = 0.5;
const WAKE_PX: f64 = 5.0;
const RUN_WAKE_PX: f64 = 26.0;

// Shake Hardly (SpinFall)
const HARD_STROKES: usize = 5;
const HARD_WITHIN: f64 = 0.85;
const HARD_LEN: f64 = 80.0;
const HARD_SPEED: f64 = 1650.0;
const HARD_EACH: f64 = 1200.0;
const HARD_EVEN: f64 = 0.28;

// Shake Gently (narrow horizontal wiggle, vertical span <= 50px)
const SOFT_STROKES: usize = 3;
const SOFT_MIN: f64 = 0.12;
const SOFT_WITHIN: f64 = 4.5;
const SOFT_LEN_MIN: f64 = 4.0;
const SOFT_Y_MAX: f64 = 50.0;
const SOFT_DUR_MIN: f64 = 0.020;
const SOFT_DUR: f64 = 1.10;
const SOFT_GROW: f64 = 2.6;
const STRAIGHT_LIM: f64 = 1.75;
const COOLDOWN: f64 = 1.1;
const QUIET: f64 = 0.26;

const ROLL_RATE_MIN: f64 = 1.15;
const ROLL_RATE_MAX: f64 = 3.0;
const ROLL_FINISH: f64 = 3.3;
const ROLL_UP: f64 = 0.0;
const ROLL_PX_MIN: f64 = 250.0;
const ROLL_PX_MAX: f64 = 4500.0;
const ROLL_QUIET: f64 = 0.16;

#[inline]
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[inline]
fn soft(v: f64, m: f64) -> f64 {
    m * (v / m).tanh()
}

#[inline]
fn sign_nz(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Exact CatCursor C1 velocity-continuous damped-offset quintic basis `[q_pos, q_vel]`.
#[inline]
fn quintic(big_t: f64, t: f64) -> [f64; 2] {
    let dur = big_t.max(1e-4);
    let u = (t / dur).clamp(0.0, 1.0);
    let u3 = u * u * u;
    let u4 = u3 * u;
    let u5 = u4 * u;
    [
        1.0 - 10.0 * u3 + 15.0 * u4 - 6.0 * u5,
        (u - 6.0 * u3 + 8.0 * u4 - 3.0 * u5) * dur,
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionSide {
    Left,
    Right,
    Both,
}

impl ActionSide {
    pub fn punch_clip(self) -> ClipId {
        match self {
            ActionSide::Left => ClipId::PunchLeft,
            ActionSide::Right => ClipId::PunchRight,
            ActionSide::Both => ClipId::PunchBoth,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShakeKind {
    Hard,
    Soft,
}

#[derive(Clone, Copy, Debug)]
struct StrokeSeg {
    len: f64,
    dur: f64,
    path: f64,
    ux: f64,
    uy: f64,
    t0: f64,
    t: f64,
    mx: f64,
    my: f64,
    min_y: f64,
    max_y: f64,
}

#[derive(Clone, Copy, Debug)]
struct CurStroke {
    px: f64,
    py: f64,
    pt: f64,
    ex: f64,
    ey: f64,
    et: f64,
    path: f64,
    path_e: f64,
    min_y: f64,
    max_y: f64,
    min_y_e: f64,
    max_y_e: f64,
}

#[derive(Clone, Copy, Debug, Default)]
struct ShakeRead {
    kind: Option<ShakeKind>,
    hold: bool,
    n: usize,
    x: f64,
    y: f64,
    len: f64,
}

struct ShakeRecognizer {
    strokes: VecDeque<StrokeSeg>,
    last_pt: Option<(f64, f64, f64)>,
    cur: Option<CurStroke>,
}

impl ShakeRecognizer {
    fn new() -> Self {
        Self {
            strokes: VecDeque::with_capacity(25),
            last_pt: None,
            cur: None,
        }
    }

    fn reset(&mut self) {
        self.strokes.clear();
        self.last_pt = None;
        self.cur = None;
    }

    fn add(&mut self, x: f64, y: f64, t: f64) -> bool {
        let Some((lx, ly, _lt)) = self.last_pt else {
            self.last_pt = Some((x, y, t));
            self.cur = Some(CurStroke {
                px: x,
                py: y,
                pt: t,
                ex: x,
                ey: y,
                et: t,
                path: 0.0,
                path_e: 0.0,
                min_y: y,
                max_y: y,
                min_y_e: y,
                max_y_e: y,
            });
            return false;
        };
        let d = (x - lx).hypot(y - ly);
        let k = self.cur.as_mut().unwrap();
        if d < 2.5 {
            if (k.ex - k.px).hypot(k.ey - k.py) < 4.0 {
                k.pt = t;
            }
            return false;
        }
        self.last_pt = Some((x, y, t));
        k.path += d;
        k.min_y = k.min_y.min(y);
        k.max_y = k.max_y.max(y);
        let cx = k.ex - k.px;
        let cy = k.ey - k.py;
        let len = cx.hypot(cy);
        if len < 4.0 {
            k.ex = x;
            k.ey = y;
            k.et = t;
            k.path_e = k.path;
            k.min_y_e = k.min_y;
            k.max_y_e = k.max_y;
            return false;
        }
        let pr = ((x - k.ex) * cx + (y - k.ey) * cy) / len;
        if pr >= 0.0 {
            k.ex = x;
            k.ey = y;
            k.et = t;
            k.path_e = k.path;
            k.min_y_e = k.min_y;
            k.max_y_e = k.max_y;
            return false;
        }
        if -pr < (0.08 * len).max(3.5) {
            return false;
        }
        let seg = StrokeSeg {
            len,
            dur: ((k.et - k.pt) / 1000.0).max(0.004),
            path: k.path_e,
            ux: cx / len,
            uy: cy / len,
            t0: k.pt,
            t: k.et,
            mx: (k.ex + k.px) * 0.5,
            my: (k.ey + k.py) * 0.5,
            min_y: k.min_y_e,
            max_y: k.max_y_e,
        };
        let d_new = (x - k.ex).hypot(y - k.ey);
        self.cur = Some(CurStroke {
            px: k.ex,
            py: k.ey,
            pt: k.et,
            ex: x,
            ey: y,
            et: t,
            path: d_new,
            path_e: d_new,
            min_y: k.ey.min(y),
            max_y: k.ey.max(y),
            min_y_e: k.ey.min(y),
            max_y_e: k.ey.max(y),
        });
        self.strokes.push_back(seg);
        if self.strokes.len() > 24 {
            self.strokes.pop_front();
        }
        true
    }

    fn chain(&self, len_min: f64, dur_max: f64) -> Vec<StrokeSeg> {
        let mut out: Vec<StrokeSeg> = Vec::new();
        for s in self.strokes.iter().rev() {
            let straight_thr = STRAIGHT_LIM + (if s.len < 36.0 { 5.5 } else { 2.0 }) / s.len;
            if s.len < len_min || s.dur > dur_max || s.path / s.len > straight_thr {
                break;
            }
            if let Some(q) = out.last() {
                if s.ux * q.ux + s.uy * q.uy > -0.35 || q.t0 - s.t > 260.0 {
                    break;
                }
            }
            out.push(*s);
        }
        out
    }

    fn read(&self, t: f64, rules: &BranchRules) -> ShakeRead {
        let c = self.chain(SOFT_LEN_MIN, 1.25);
        let live: &[StrokeSeg] = if !c.is_empty() && t - c[0].t < 850.0 {
            &c
        } else {
            &[]
        };
        let mut r = ShakeRead::default();
        if live.is_empty() {
            return r;
        }
        r.n = live.len();
        let two_n = live.len().min(2);
        for s in &live[..two_n] {
            r.x += s.mx / two_n as f64;
            r.y += s.my / two_n as f64;
            r.len = r.len.max(s.len);
        }
        let y_span_of = |arr: &[StrokeSeg]| -> f64 {
            let mut mn = f64::INFINITY;
            let mut mx = f64::NEG_INFINITY;
            for s in arr {
                mn = mn.min(s.min_y);
                mx = mx.max(s.max_y);
            }
            if mx >= mn { mx - mn } else { 0.0 }
        };
        let evenness = |arr: &[StrokeSeg]| -> f64 {
            let mut mn = f64::INFINITY;
            let mut mx = f64::NEG_INFINITY;
            for s in arr {
                mn = mn.min(s.len);
                mx = mx.max(s.len);
            }
            if mx > 0.0 { mn / mx } else { 0.0 }
        };
        if live.len() >= SOFT_STROKES {
            let head = &live[..SOFT_STROKES];
            let head_len: f64 = head.iter().map(|s| s.len).sum();
            let head_dur: f64 = head.iter().map(|s| s.dur).sum();
            let head_fast = head_dur > 0.0
                && head_len / head_dur >= HARD_EACH
                && head.iter().all(|s| s.len / s.dur >= HARD_EACH);
            r.hold = y_span_of(head) <= SOFT_Y_MAX || head_fast;
        }
        if live.len() >= HARD_STROKES {
            let a = &live[..HARD_STROKES];
            let len: f64 = a.iter().map(|s| s.len).sum();
            let dur: f64 = a.iter().map(|s| s.dur).sum();
            if dur <= HARD_WITHIN
                && len / a.len() as f64 >= HARD_LEN
                && len / dur >= HARD_SPEED
                && a.iter().all(|s| s.len / s.dur >= HARD_EACH)
                && evenness(a) >= HARD_EVEN
            {
                r.kind = Some(ShakeKind::Hard);
                return r;
            }
        }
        let soft_len_max = rules.soft_len_max.max(SOFT_LEN_MIN + 10.0);
        let soft_speed_min = rules.soft_speed_min;
        let soft_speed_max = rules.soft_speed_max.max(soft_speed_min + 50.0);
        let soft_even = rules.soft_even;
        let a: Vec<StrokeSeg> = live
            .iter()
            .copied()
            .filter(|s| {
                t - s.t0 < SOFT_WITHIN * 1000.0 && s.len <= soft_len_max && s.dur >= SOFT_DUR_MIN
            })
            .collect();
        let contiguous = a.len() >= SOFT_STROKES
            && a.iter()
                .zip(live.iter())
                .all(|(x, y)| (x.t0 - y.t0).abs() < 1e-6);
        if contiguous {
            let n = a.len();
            let len: f64 = a.iter().map(|s| s.len).sum();
            let dur: f64 = a.iter().map(|s| s.dur).sum();
            let sp = |b: &[StrokeSeg]| -> f64 {
                let l: f64 = b.iter().map(|s| s.len).sum();
                let d: f64 = b.iter().map(|s| s.dur).sum();
                if d > 0.0 { l / d } else { 0.0 }
            };
            let last = &a[..SOFT_STROKES];
            let y_span = y_span_of(last);
            let drift =
                (last[0].mx - last[last.len() - 1].mx).hypot(last[0].my - last[last.len() - 1].my);
            let k = self.cur.unwrap();
            let now_dur = ((k.et - k.pt) / 1000.0).max(0.03);
            let cur_len = (k.ex - k.px).hypot(k.ey - k.py);
            let ramping_to_hard = (a.len() > 2
                && sp(&a[..2]) > SOFT_GROW * sp(&a[2..])
                && sp(&a[..2]) >= HARD_SPEED * 0.85)
                || (cur_len > 0.65 * a[0].len
                    && cur_len / now_dur > SOFT_GROW * len / dur
                    && cur_len / now_dur >= HARD_SPEED * 0.85);
            if y_span <= SOFT_Y_MAX
                && (t - a[n - 1].t0) / 1000.0 >= SOFT_MIN
                && dur / n as f64 <= SOFT_DUR
                && len / dur >= soft_speed_min
                && len / dur < soft_speed_max
                && sp(&a[..2]) < soft_speed_max
                && evenness(last) >= soft_even
                && drift < 2.6 * (len / n as f64) + 36.0
                && !ramping_to_hard
            {
                r.kind = Some(ShakeKind::Soft);
            }
        }
        r
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gait {
    Idle,
    Walk,
    Run,
    Fly,
}

#[derive(Clone, Copy, Debug)]
pub enum BuddyEvent {
    StateChanged {
        state: &'static str,
        prev: &'static str,
    },
    Hit {
        side: ActionSide,
        x: f64,
        y: f64,
    },
    Meow {
        loud: f64,
    },
    StretchYawn,
    ScratchSqueak,
    ToyKick {
        toy_idx: usize,
        dir_x: f64,
        dir_z: f64,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct FormationDrive {
    pub x_px: f64,
    pub y_px: f64,
    pub max_speed: f64,
    pub accel: f64,
    /// Optional acceleration inertia time constant (seconds) used when `!walk_only` and
    /// accelerating (`des_spd > cur_spd`) so rear followers naturally stretch on mouse acceleration.
    pub accel_tau: f64,
    /// Optional Hooke's-law elastic follow time constant (seconds) for `!walk_only` chasing:
    /// produces a natural velocity-proportional stretch (`stretch_px ≈ speed * follow_tau`) while
    /// moving, and springs smoothly back to zero as the ahead character slows down!
    pub follow_tau: f64,
    pub slow_radius: f64,
    pub walk_only: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct GripInfo {
    pub x: f64,
    pub y: f64,
    pub g: f64,
    pub on: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct BuddyFrame {
    pub pose: Pose,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub state: &'static str,
    pub hotspot: (f64, f64),
    pub grip: Option<GripInfo>,
    pub away: f64,
    pub hat_sway: [f64; 3],
}

#[derive(Clone, Copy, Debug)]
struct ActiveOneShot {
    clip: ClipId,
    t: f64,
    dur: f64,
    looped: bool,
    hit_emitted: bool,
    yawn_emitted: bool,
    scratch_emitted: bool,
    action_side: Option<ActionSide>,
    demo: bool,
    hx: Option<f64>,
    hz: Option<f64>,
    sh_len: f64,
    far: f64,
    turn_to: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
struct NearbyToy {
    idx: usize,
    x: f64,
    z: f64,
}

#[derive(Clone, Copy, Debug)]
struct Dash {
    v: f64,
    max: f64,
}

#[derive(Clone, Copy, Debug)]
struct ActivePunch {
    side: ActionSide,
    t: f64,
    hit: bool,
    chained: bool,
    hx: Option<f64>,
    hz: Option<f64>,
    mv: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
struct GripState {
    on: bool,
    g: f64,
    h: f64,
    #[allow(dead_code)]
    dy: f64,
    t: f64,
    phase: f64,
    until: f64,
    x: f64,
    z: f64,
}

#[derive(Clone, Copy, Debug)]
struct WheelState {
    d: f64,
    dir: f64,
    rate: f64,
    until: f64,
    demo: f64,
    drag: bool,
    drag_dist: f64,
    drag_vx: f64,
    drag_vz: f64,
    drag_yaw: Option<f64>,
    target_yaw: Option<f64>,
    pending: bool,
    anchor_ptr: Option<(f64, f64)>,
    settle_t: f64,
}

impl Default for WheelState {
    fn default() -> Self {
        Self {
            d: 0.0,
            dir: 1.0,
            rate: 0.0,
            until: -1e9,
            demo: -1e9,
            drag: false,
            drag_dist: 0.0,
            drag_vx: 0.0,
            drag_vz: 0.0,
            drag_yaw: None,
            target_yaw: None,
            pending: false,
            anchor_ptr: None,
            settle_t: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct BlendState {
    dur: f64,
    t: f64,
    fresh: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct LagState {
    vx: f64,
    vz: f64,
    tx: f64,
    tz: f64,
    ax: f64,
    az: f64,
}

#[derive(Clone, Copy, Debug, Default)]
struct LookState {
    yaw: f64,
    ex: f64,
    ey: f64,
    w: f64,
}

#[derive(Clone, Copy, Debug)]
struct Stroll {
    to: f64,
    w: f64,
}

/// 방안 2: Walks on foot (`Walk` gait + bipedal steps) to a clean in-bounds lie/rest spot,
/// pivots feet smoothly to target yaw, and then transitions in-place with zero floor sliding!
#[derive(Clone, Copy, Debug)]
struct IdleWalkTarget {
    x: f64,
    z: f64,
    yaw: f64,
    next_clip: ClipId,
    stand_wait: f64,
    turning: bool,
}

#[derive(Clone, Copy, Debug)]
struct FootStep {
    u: f64,
    dur: f64,
    x: f64,
    z: f64,
    h: f64,
    tx: Option<f64>,
    tz: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default)]
struct FootState {
    init: bool,
    x: f64,
    z: f64,
    y: f64,
    bx: f64,
    bz: f64,
    rx: f64,
    rz: f64,
    h: f64,
    curl: f64,
    step: Option<FootStep>,
    down: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct HatPhysics {
    x: f64,
    y: f64,
    z: f64,
    vx: f64,
    vy: f64,
    vz: f64,
}

pub struct BuddyController {
    pub clips: BuddyClips,
    pub rules: BranchRules,
    pub events: Vec<BuddyEvent>,
    pending_events: Vec<BuddyEvent>,
    se: f64,
    depth_k: f64,
    scale: f64,
    wings_enabled: bool,
    bounds_w: f64,
    bounds_h: f64,

    // Position & facing in rig units (1:1 identical to CatCursor!)
    rx: f64,
    rz: f64,
    vx: f64,
    vz: f64,
    yaw: f64,
    yaw_v: f64,
    turn_sign: f64,
    want: f64,
    hp_x: f64,
    hp_z: f64,
    dash: Option<Dash>,
    pushed: f64,
    about: bool,
    push_side: f64,
    stroll: Option<Stroll>,
    speed: f64,
    slow_t: f64,
    fast_t: f64,

    // Cursor tracking & stillness anchor (exact CatCursor history + velocity lookahead!)
    ptr_x: f64,
    ptr_y: f64,
    ptr_t: Option<f64>,
    ptr_seen: bool,
    ptr_hist: VecDeque<(f64, f64, f64)>,
    anchor_x: f64,
    anchor_y: f64,
    still_time: f64,
    wake_anchor: Option<(f64, f64)>,

    // Gait & locomotion (CatCursor GripState layers crouched DragPush/ToyPush over live Walk/Idle!)
    gait: Gait,
    gait_phase: f64,
    grip: Option<GripState>,
    toy_push_target: Option<(f64, f64)>,

    // World-pinned bipedal feet for CatCursor-identical sidestepping & Walk/Run phase matching
    feet: [FootState; 2],

    // Exact CatCursor WheelState & Roll physics (forward/reverse spin + 65° side stroll + middle-drag smooth yaw)
    wheel: WheelState,
    roll_active: bool,
    roll_phase: f64,
    roll_v: f64,
    roll_sum: f64,

    // Independent upper-body Punch overlay + rapid-click queue + Dash `waiting` queue (exact CatCursor!)
    punch: Option<ActivePunch>,
    punch_q: VecDeque<ActionSide>,
    waiting: Option<Vec<ActionSide>>,

    // One-shot / scripted states (Shake Gently, SpinFall, LieDown, Wake, Stretch, Scratch, Demo)
    active: Option<ActiveOneShot>,
    sleeping: bool,
    sleep_phase: f64,
    // Exact CatCursor Loading state machine + independent forehead spinner overlay (`spin_a`, `spin_t`)
    loading: bool,
    load_until: f64,
    loading_pose_active: bool,
    load_phase: f64,
    spin_a: f64,
    spin_t: f64,
    spin_rate: f64,
    eyes_phase: f64,
    hop: f64,

    // Idle cycling + 방안 2 Walk-to-LieSpot transition
    idle_mode: ClipId,
    idle_phase: f64,
    idle_since_move: f64,
    idle_switch_timer: f64,
    idle_rest_timer: f64,
    idle_walk: Option<IdleWalkTarget>,

    // Nearby toy Idle foot kick
    nearby_toy: Option<NearbyToy>,
    toy_kick_active: bool,
    toy_kick_phase: f64,
    toy_kick_hit_done: bool,

    // Vocal overlay
    meow_t: Option<(f64, f64)>, // (elapsed, loud)

    // Shake recognizer (CatCursor-matched armed / cool_until / cool_soft / hold state machine)
    shake: ShakeRecognizer,
    shake_info: ShakeRead,
    last_shake_t: f64,
    fired: Option<ClipId>,
    armed: bool,
    block_soft: bool,
    cool_until: f64,
    cool_soft: f64,
    hold: f64,
    hold_x: f64,
    hold_z: f64,
    clock_ms: f64,

    // Exact CatCursor velocity-continuous damped-offset quintic BlendState
    cur: [f64; BLEND_CHANNELS],
    prv: [f64; BLEND_CHANNELS],
    raw: [f64; BLEND_CHANNELS],
    off: [f64; BLEND_CHANNELS],
    vel: [f64; BLEND_CHANNELS],
    bl: Option<BlendState>,
    last_dt: f64,
    last_state: &'static str,

    // Exact CatCursor secondary inertia (head/ear/tail LagState + wind drag + LookState gaze + 4-substep HatPhysics)
    lag: LagState,
    look: LookState,
    tail_x: f64,
    tail_v: f64,
    wind_drag: f64,
    hat: HatPhysics,
    rng: u64,

    // Multi-character formation & multi-monitor union body-center clamping
    monitors: Vec<MonitorRect>,
    multi_mode: bool,
    is_leader: bool,
    formation_drive: Option<FormationDrive>,
    lying_fd_anchor: Option<(f64, f64)>,
    shake_detect_enabled: bool,
    last_started_shake: Option<ClipId>,
}

impl BuddyController {
    pub fn new(w: f64, h: f64, scale: f64) -> Self {
        let se = ELEVATION.sin();
        let depth_k = se.powf(0.62);
        let sc = scale.clamp(0.4, 2.5);
        let clips = BuddyClips::new();
        let idle0 = clips.idle0;
        let mut cur = [0.0; BLEND_CHANNELS];
        idle0.read_blend(&mut cur);
        let px0 = w * 0.5;
        let py0 = h * 0.5;
        let fx0 = px0 / sc;
        let fz0 = py0 / (sc * se);
        let heading = HERO;
        Self {
            clips,
            rules: BranchRules::default(),
            events: Vec::new(),
            pending_events: Vec::new(),
            se,
            depth_k,
            scale: sc,
            wings_enabled: false,
            bounds_w: w.max(200.0),
            bounds_h: h.max(200.0),
            rx: fx0 - D_REACH * heading.sin(),
            rz: fz0 - D_REACH * heading.cos(),
            vx: 0.0,
            vz: 0.0,
            yaw: heading,
            yaw_v: 0.0,
            turn_sign: 0.0,
            want: heading,
            hp_x: fx0,
            hp_z: fz0,
            dash: None,
            pushed: 0.0,
            about: false,
            push_side: 0.0,
            stroll: None,
            speed: 0.0,
            slow_t: 0.0,
            fast_t: 0.0,
            ptr_x: px0,
            ptr_y: py0,
            ptr_t: None,
            ptr_seen: false,
            ptr_hist: VecDeque::with_capacity(410),
            anchor_x: px0,
            anchor_y: py0,
            still_time: 0.0,
            wake_anchor: None,
            gait: Gait::Idle,
            gait_phase: 0.0,
            grip: None,
            toy_push_target: None,
            feet: [FootState::default(); 2],
            wheel: WheelState::default(),
            roll_active: false,
            roll_phase: 0.0,
            roll_v: 0.0,
            roll_sum: 0.0,
            punch: None,
            punch_q: VecDeque::with_capacity(4),
            waiting: None,
            active: None,
            sleeping: false,
            sleep_phase: 0.0,
            loading: false,
            load_until: -1e9,
            loading_pose_active: false,
            load_phase: 0.0,
            spin_a: 0.0,
            spin_t: 0.0,
            spin_rate: 2.0 / ClipId::Loading.meta().duration.max(0.5),
            eyes_phase: 0.0,
            hop: 0.0,
            idle_mode: ClipId::Idle,
            idle_phase: 0.0,
            idle_since_move: 0.0,
            idle_switch_timer: 16.0,
            idle_rest_timer: 0.0,
            idle_walk: None,
            nearby_toy: None,
            toy_kick_active: false,
            toy_kick_phase: 0.0,
            toy_kick_hit_done: false,
            meow_t: None,
            shake: ShakeRecognizer::new(),
            shake_info: ShakeRead::default(),
            last_shake_t: -1e9,
            fired: None,
            armed: true,
            block_soft: false,
            cool_until: -1e9,
            cool_soft: -1e9,
            hold: 0.0,
            hold_x: fx0,
            hold_z: fz0,
            clock_ms: 0.0,
            cur,
            prv: cur,
            raw: cur,
            off: [0.0; BLEND_CHANNELS],
            vel: [0.0; BLEND_CHANNELS],
            bl: None,
            last_dt: 1.0 / 60.0,
            last_state: "idle",
            lag: LagState::default(),
            look: LookState::default(),
            tail_x: 0.0,
            tail_v: 0.0,
            wind_drag: 0.0,
            hat: HatPhysics::default(),
            rng: 0xC4FE_BABE_9E37_79B9,
            monitors: Vec::new(),
            multi_mode: false,
            is_leader: true,
            formation_drive: None,
            lying_fd_anchor: None,
            shake_detect_enabled: true,
            last_started_shake: None,
        }
    }

    #[inline]
    fn fx(&self, px: f64) -> f64 {
        px / self.scale
    }

    #[inline]
    fn fz(&self, py: f64) -> f64 {
        py / (self.scale * self.se)
    }

    #[inline]
    fn sx(&self, x: f64) -> f64 {
        x * self.scale
    }

    #[inline]
    fn sy(&self, z: f64) -> f64 {
        z * self.scale * self.se
    }

    #[inline]
    fn rand01(&mut self) -> f64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        ((x >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    pub fn set_wings(&mut self, on: bool) {
        self.wings_enabled = on;
    }

    pub fn yaw(&self) -> f64 {
        self.yaw
    }

    pub fn pos_screen(&self) -> (f64, f64) {
        (self.sx(self.rx), self.sy(self.rz))
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    pub fn set_scale(&mut self, scale: f64) {
        let v = scale.clamp(0.4, 2.5);
        if (v - self.scale).abs() < 1e-6 {
            return;
        }
        let ax = self.fx(self.ptr_x);
        let az = self.fz(self.ptr_y);
        self.scale = v;
        let kx = self.fx(self.ptr_x) - ax;
        let kz = self.fz(self.ptr_y) - az;
        self.rx += kx;
        self.rz += kz;
        self.hp_x += kx;
        self.hp_z += kz;
        for f in &mut self.feet {
            if !f.init {
                continue;
            }
            f.x += kx;
            f.z += kz;
            if let Some(st) = f.step.as_mut() {
                st.x += kx;
                st.z += kz;
                if let Some(tx) = st.tx.as_mut() {
                    *tx += kx;
                }
                if let Some(tz) = st.tz.as_mut() {
                    *tz += kz;
                }
            }
        }
    }

    pub fn set_bounds(&mut self, w: f64, h: f64) {
        self.bounds_w = w.max(200.0);
        self.bounds_h = h.max(200.0);
    }

    pub fn seed_rng(&mut self, seed: u64) {
        self.rng = seed ^ 0x9E37_79B9_7F4A_7C15;
        if self.rng == 0 {
            self.rng = 0xCAFE_BABE_1234_5678;
        }
        self.schedule_next_idle_switch();
    }

    pub fn set_monitors(&mut self, monitors: &[MonitorRect]) {
        self.monitors.clear();
        self.monitors.extend_from_slice(monitors);
    }

    fn project_body_center_in_monitors(&self, bx: f64, by: f64) -> (f64, f64, f64) {
        if self.monitors.is_empty() {
            return (bx, by, 0.0);
        }
        for m in &self.monitors {
            if m.contains(bx, by) {
                return (bx, by, 0.0);
            }
        }
        let mut best_x = bx;
        let mut best_y = by;
        let mut best_d = f64::INFINITY;
        for m in &self.monitors {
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

    fn clamp_rig_to_monitors(&self, rx: f64, rz: f64) -> (f64, f64) {
        if self.monitors.is_empty() {
            return (rx, rz);
        }
        let ax = self.sx(rx);
        let ay = self.sy(rz);
        let by_off = BODY_CENTER_Y_OFFSET * self.scale;
        let (px, py, dist) = self.project_body_center_in_monitors(ax, ay - by_off);
        if dist <= 1e-6 {
            (rx, rz)
        } else {
            (self.fx(px), self.fz(py + by_off))
        }
    }

    pub fn set_multi_mode(&mut self, multi: bool) {
        self.multi_mode = multi;
        if !multi {
            self.is_leader = true;
            self.lying_fd_anchor = None;
        }
    }

    pub fn set_is_leader(&mut self, leader: bool) {
        self.is_leader = leader;
        if !leader {
            self.lying_fd_anchor = None;
        }
    }

    pub fn set_formation_drive(&mut self, drive: Option<FormationDrive>) {
        self.formation_drive = drive;
        if drive.is_some() {
            self.stroll = None;
        }
    }

    pub fn set_shake_detect(&mut self, on: bool) {
        self.shake_detect_enabled = on;
        if !on {
            self.shake.reset();
            self.shake_info = ShakeRead::default();
        }
    }

    pub fn poll_started_shake(&mut self) -> Option<(ClipId, f64, (f64, f64))> {
        let clip = self.last_started_shake.take()?;
        let len_px = self.active.map(|a| a.sh_len * self.scale).unwrap_or(40.0);
        let anchor_px = self
            .active
            .and_then(|a| Some((self.sx(a.hx?), self.sy(a.hz?))))
            .unwrap_or((self.ptr_x, self.ptr_y));
        Some((clip, len_px, anchor_px))
    }

    pub fn trigger_sync_shake(&mut self, clip: ClipId, shake_len_px: f64, anchor_px: (f64, f64)) {
        self.shake_info.len = shake_len_px.max(40.0);
        self.shake_info.x = anchor_px.0;
        self.shake_info.y = anchor_px.1;
        self.hold_x = self.fx(anchor_px.0);
        self.hold_z = self.fz(anchor_px.1);
        self.fired = Some(clip);
    }

    pub fn snap_to_pos(&mut self, x_px: f64, y_px: f64, ptr_x_px: f64, ptr_y_px: f64) {
        self.ptr_x = ptr_x_px;
        self.ptr_y = ptr_y_px;
        self.ptr_seen = true;
        self.anchor_x = ptr_x_px;
        self.anchor_y = ptr_y_px;
        self.rx = self.fx(x_px);
        self.rz = self.fz(y_px);
        self.hp_x = self.fx(ptr_x_px);
        self.hp_z = self.fz(ptr_y_px);
        self.vx = 0.0;
        self.vz = 0.0;
        let dx = self.fx(ptr_x_px) - self.rx;
        let dz = self.fz(ptr_y_px) - self.rz;
        let aim = if dx.hypot(dz) > 4.0 {
            dx.atan2(dz)
        } else {
            HERO
        };
        self.yaw = aim;
        self.want = aim;
        self.yaw_v = 0.0;
        self.dash = None;
        self.stroll = None;
        self.idle_walk = None;
        self.lying_fd_anchor = None;
        self.active = None;
        self.sleeping = false;
        self.gait = Gait::Idle;
        self.idle_mode = ClipId::Idle;
        self.still_time = 0.0;
        for f in &mut self.feet {
            *f = FootState::default();
        }
    }

    pub fn still_time(&self) -> f64 {
        self.still_time
    }

    pub fn current_speed(&self) -> f64 {
        self.speed
    }

    /// True instantaneous rig-unit ground speed (`|vx, vz|`) from the most recent step —
    /// un-filtered and un-attenuated so formation followers track the ahead character's exact speed!
    pub fn raw_speed(&self) -> f64 {
        self.vx.hypot(self.vz)
    }

    pub fn is_busy_action(&self) -> bool {
        self.is_dragging()
            || self.roll_active
            || self.wheel.pending
            || self.punch.is_some()
            || self.waiting.is_some()
            || self.dash.is_some()
            || self.active.is_some()
    }

    /// True while performing an in-place wheel scroll (vertical/horizontal wheel, NOT middle-drag).
    pub fn is_wheel_in_place(&self) -> bool {
        !self.wheel.drag && (self.roll_active || self.wheel.pending || self.wheel.settle_t > 0.0)
    }

    pub fn set_loading(&mut self, on: bool) {
        self.loading = on;
    }

    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.grip.map(|g| g.on).unwrap_or(false)
    }

    pub fn is_wheel_dragging(&self) -> bool {
        self.wheel.drag
    }

    pub fn is_wheel_or_roll_active(&self) -> bool {
        self.roll_active || self.wheel.drag || self.wheel.pending
    }

    pub fn has_nearby_toy(&self) -> bool {
        self.nearby_toy.is_some()
    }

    pub fn is_toy_kicking(&self) -> bool {
        self.toy_kick_active
    }

    pub fn is_idle_standing(&self) -> bool {
        self.gait == Gait::Idle
            && self.active.is_none()
            && !self.sleeping
            && !self.roll_active
            && self.grip.is_none()
            && self.dash.is_none()
            && self.idle_walk.is_none()
            && !Self::is_lying_idle(self.idle_mode)
    }

    /// Exact CatCursor `grab(height, dy, until)`: initiates smooth layered grip/push over live `Walk`/`Idle`!
    /// `height > 4.0` indicates toy ball push (`ToyPush`), `height <= 4.0` indicates desktop drag (`DragPush`).
    pub fn grab(&mut self, height: f64, dy: f64, until: f64) -> bool {
        if self
            .active
            .map(|a| a.clip == ClipId::SpinFall && !a.demo)
            .unwrap_or(false)
        {
            return false;
        }
        self.stroll = None;
        self.idle_walk = None;
        self.dash = None;
        self.waiting = None;
        self.punch = None;
        self.punch_q.clear();
        let was_non_idle = self.sleeping
            || self.loading_pose_active
            || self.toy_kick_active
            || self.roll_active
            || self.idle_mode != ClipId::Idle;
        self.roll_active = false;
        self.wheel.drag = false;
        self.wheel.until = -1e9;
        self.wheel.pending = false;
        self.wheel.target_yaw = None;
        self.pushed = 0.0;
        self.about = false;
        self.still_time = 0.0;
        self.anchor_x = self.ptr_x;
        self.anchor_y = self.ptr_y;
        self.idle_since_move = 0.0;
        self.idle_rest_timer = 0.0;
        self.sleeping = false;
        self.loading_pose_active = false;
        self.toy_kick_active = false;
        self.idle_mode = ClipId::Idle;
        if was_non_idle {
            self.start_blend(0.16);
        }
        if let Some(a) = self.active {
            if !matches!(a.clip, ClipId::SpinFall) {
                self.active = None;
                self.start_blend(0.16);
            }
        }
        let old = self.grip;
        self.grip = Some(GripState {
            on: true,
            g: old.map(|o| o.g).unwrap_or(0.0),
            h: height,
            dy,
            t: old.map(|o| o.t).unwrap_or(0.0),
            phase: old.map(|o| o.phase).unwrap_or(0.0),
            until,
            x: 0.0,
            z: 0.0,
        });
        true
    }

    /// Exact CatCursor `drop_grip()`: lets `g.g` smoothly decay back to 0 instead of snapping!
    pub fn drop_grip(&mut self) {
        if let Some(g) = self.grip.as_mut() {
            g.on = false;
        }
        self.toy_push_target = None;
    }

    /// Sets the exact ground-plane center `(toy.x, toy.z * se)` of the ball being pushed,
    /// so the buddy aligns dead-center behind the ball in 3D space!
    pub fn set_toy_push_target(&mut self, ground_xy: Option<(f64, f64)>) {
        self.toy_push_target = ground_xy;
    }

    pub fn set_nearby_toy(&mut self, toy: Option<(usize, f64, f64)>) {
        self.nearby_toy = toy.map(|(idx, x, y)| NearbyToy {
            idx,
            x: self.fx(x),
            z: self.fz(y),
        });
    }

    pub fn apply_custom_pack(&mut self, pack: &CustomAnimPack) {
        self.rules = pack.branch_rules.sanitized();
        self.clips.apply_custom_pack(pack);
    }

    /// Exact CatCursor velocity-continuous `blend(dur)` trigger.
    fn start_blend(&mut self, dur: f64) {
        if dur <= 0.0 {
            self.bl = None;
            return;
        }
        self.bl = Some(BlendState {
            dur: dur.clamp(0.05, 0.90),
            t: 0.0,
            fresh: true,
        });
    }

    fn start_dash(&mut self) {
        let d = (self.fx(self.ptr_x) - self.rx).hypot(self.fz(self.ptr_y) - self.rz) - D_REACH;
        self.dash = Some(Dash {
            v: 0.0,
            max: (d / DASH_TIME).clamp(500.0, 9000.0),
        });
    }

    pub fn snap_to(&mut self, x: f64, y: f64) {
        let fx = self.fx(x);
        let fz = self.fz(y);
        self.rx = fx - D_REACH * self.yaw.sin();
        self.rz = fz - D_REACH * self.yaw.cos();
        self.hp_x = fx;
        self.hp_z = fz;
        self.ptr_x = x;
        self.ptr_y = y;
        self.ptr_seen = true;
        self.ptr_hist.clear();
        self.anchor_x = x;
        self.anchor_y = y;
        self.vx = 0.0;
        self.vz = 0.0;
        self.speed = 0.0;
        self.dash = None;
        self.stroll = None;
        self.idle_walk = None;
        self.lying_fd_anchor = None;
        self.pushed = 0.0;
        self.about = false;
        self.push_side = 0.0;
        self.still_time = 0.0;
        self.want = self.yaw;
        self.grip = None;
        self.toy_push_target = None;
        self.sleeping = false;
        self.loading_pose_active = false;
        self.load_until = -1e9;
        self.spin_a = 0.0;
        self.spin_t = 0.0;
        self.wheel = WheelState::default();
        self.roll_active = false;
        self.roll_phase = 0.0;
        self.roll_v = 0.0;
        self.roll_sum = 0.0;
        self.punch = None;
        self.punch_q.clear();
        self.waiting = None;
        self.lag = LagState::default();
        self.look = LookState::default();
        self.tail_x = 0.0;
        self.tail_v = 0.0;
        self.hop = 0.0;
        for f in &mut self.feet {
            f.init = false;
            f.step = None;
        }
    }

    fn pointer_vel(&self) -> (f64, f64) {
        let h = &self.ptr_hist;
        if h.len() < 2 {
            return (0.0, 0.0);
        }
        let last = *h.back().unwrap();
        let t1 = self.clock_ms.max(last.2);
        let t0 = t1 - 50.0;
        let mut i = h.len() - 1;
        while i > 0 && h[i].2 > t0 {
            i -= 1;
        }
        let mut a = h[i];
        if a.2 < t0 && i + 1 < h.len() {
            let b = h[i + 1];
            let u = ((t0 - a.2) / (b.2 - a.2).max(1.0)).clamp(0.0, 1.0);
            if b.2 - a.2 > 120.0 {
                a = b;
            } else {
                a = (mix(a.0, b.0, u), mix(a.1, b.1, u), t0);
            }
        }
        ((last.0 - a.0) / 0.05, (last.1 - a.1) / 0.05)
    }

    /// Exact CatCursor `rest_yaw()`: picks the nearest in-bounds angle in `[-1.35, -0.50]`
    /// (upper-right oblique arc around the cursor at exact radius `D_REACH = 41.8`).
    fn rest_yaw(&self) -> f64 {
        let y0 = wrap(self.yaw);
        let lo = -1.35;
        let hi = -0.50;
        let off = |a: f64| -> f64 {
            let x = self.sx(self.fx(self.ptr_x) - D_REACH * a.sin());
            let y = self.sy(self.fz(self.ptr_y) - D_REACH * a.cos());
            if !self.monitors.is_empty() {
                let by = y - BODY_CENTER_Y_OFFSET * self.scale;
                let (_, _, dist) = self.project_body_center_in_monitors(x, by);
                if dist <= 1e-6 {
                    0.0
                } else {
                    0.06 * dist / self.scale + 50.0
                }
            } else {
                let w_term = if self.bounds_w.is_finite() {
                    (20.0 - x / self.scale)
                        .max(x / self.scale - (self.bounds_w / self.scale - 20.0))
                        .max(0.0)
                } else {
                    0.0
                };
                let h_term = if y > 60.0 * self.scale && y < self.bounds_h {
                    0.0
                } else {
                    50.0
                };
                0.06 * w_term + h_term
            }
        };
        if y0 > lo && y0 < hi && off(y0) == 0.0 {
            return y0;
        }
        let mut best = HERO;
        let mut bd = 1e9;
        for i in -20..=20 {
            let a = i as f64 * PI / 20.0;
            let d = wrap(a - y0).abs()
                + 3.0 * wrap(a - a.clamp(lo + 0.25, hi - 0.25)).abs()
                + off(a);
            if d < bd {
                bd = d;
                best = a;
            }
        }
        best
    }

    pub fn on_pointer(&mut self, x: f64, y: f64, t_ms: f64) {
        let mut t = if t_ms.is_finite() { t_ms } else { self.clock_ms };
        if !self.ptr_seen {
            self.clock_ms = t;
            self.snap_to(x, y);
            self.ptr_t = Some(t);
            return;
        }
        let d = (x - self.ptr_x).hypot(y - self.ptr_y);
        let gap = match self.ptr_t {
            Some(pt) => {
                if t < pt {
                    t = pt;
                }
                t - pt
            }
            None => 1e9,
        };
        let jump = d > JUMP_PX && gap > 70.0;
        self.clock_ms = t;
        self.ptr_x = x;
        self.ptr_y = y;
        self.ptr_t = Some(t);
        if jump {
            self.start_dash();
            self.shake.reset();
            self.ptr_hist.clear();
        }
        if d > 0.1 || self.ptr_hist.is_empty() {
            self.ptr_hist.push_back((x, y, t));
            if self.ptr_hist.len() > 400 {
                self.ptr_hist.drain(..200);
            }
        }

        // Wake smoothly from Sleep if pointer moves noticeably
        if self.sleeping {
            let anchor = *self.wake_anchor.get_or_insert((x, y));
            let moved = (x - anchor.0).hypot(y - anchor.1);
            if moved > WAKE_PX {
                self.wake_anchor = None;
                self.sleeping = false;
                self.loading_pose_active = false;
                self.stroll = None;
                self.active = None;
                let fast = moved > RUN_WAKE_PX;
                if fast {
                    self.hop = 1.0;
                    self.start_blend(0.18);
                } else {
                    self.start_blend(0.36);
                }
            }
        }

        // Exact CatCursor anchor-based stir check (reliable at any polling rate 60Hz..1000Hz+).
        // While still `sleeping` (didn't cross `WAKE_PX` above), ignore micro-jitter so multi-char
        // Leader's `lying_fd_anchor` and sleep state aren't disturbed below `WAKE_PX`!
        let need = if self.idle_mode != ClipId::Idle
            || self.toy_kick_active
            || self
                .active
                .map(|a| matches!(a.clip, ClipId::IdleStretch | ClipId::IdleScratch))
                .unwrap_or(false)
        {
            3.5
        } else {
            2.5
        };
        let moved_from_anchor = (x - self.anchor_x).hypot(y - self.anchor_y);
        if let Some((wax, way)) = self.wheel.anchor_ptr {
            if (x - wax).hypot(y - way) > 6.0 {
                self.wheel.anchor_ptr = None;
                self.wheel.settle_t = 0.0;
            }
        }
        if !self.sleeping && moved_from_anchor > need {
            self.wheel.settle_t = 0.0;
            self.anchor_x = x;
            self.anchor_y = y;
            self.still_time = 0.0;
            self.idle_since_move = 0.0;
            self.idle_rest_timer = 0.0;
            self.stroll = None;
            self.idle_walk = None;
            self.lying_fd_anchor = None;
            if self.loading_pose_active {
                self.loading_pose_active = false;
                self.idle_mode = ClipId::Idle;
                self.gait = Gait::Idle;
                self.start_blend(0.16);
            }
            if self.toy_kick_active {
                self.toy_kick_active = false;
                self.toy_kick_phase = 0.0;
                self.toy_kick_hit_done = false;
                self.start_blend(0.24);
            }
            if self.idle_mode != ClipId::Idle {
                self.idle_mode = ClipId::Idle;
                self.start_blend(0.34);
            }
            if let Some(a) = self.active {
                if matches!(a.clip, ClipId::IdleStretch | ClipId::IdleScratch) && !a.demo {
                    self.active = None;
                    self.start_blend(0.36);
                }
            }
        }

        // Exact CatCursor shake recognizer & judge (skip while gripping, middle-drag rolling, teleporting, or follower)
        if self.shake_detect_enabled && !jump && !self.is_dragging() && !self.wheel.drag {
            if self.shake.add(x, y, t) {
                self.judge(t);
            }
        }
    }

    #[inline]
    fn is_shake_gently(clip: ClipId) -> bool {
        matches!(
            clip,
            ClipId::GentleSpin | ClipId::ButtWiggle | ClipId::BellyFlutter
        )
    }

    fn judge(&mut self, t: f64) {
        let r = self.shake.read(t, &self.rules);
        self.shake_info = r;
        if r.n >= 3 {
            self.last_shake_t = t;
        }
        let Some(kind) = r.kind else {
            return;
        };
        let active_clip = self.active.map(|a| a.clip);
        if active_clip == Some(ClipId::SpinFall)
            || self.grip.is_some()
            || self.wheel.drag
            || !self.armed
            || t < self.cool_until
        {
            return;
        }
        if kind == ShakeKind::Soft
            && (self.block_soft
                || t < self.cool_soft
                || active_clip.map(Self::is_shake_gently).unwrap_or(false))
        {
            return;
        }
        let chosen = match kind {
            ShakeKind::Hard => ClipId::SpinFall,
            ShakeKind::Soft => self.pick_shake_gently_clip(),
        };
        self.fired = Some(chosen);
        self.armed = false;
    }

    pub fn on_click(&mut self, side: ActionSide) {
        if self.is_dragging()
            || self.wheel.drag
            || self
                .active
                .map(|a| a.clip == ClipId::SpinFall && !a.demo)
                .unwrap_or(false)
        {
            return;
        }
        self.still_time = 0.0;
        self.anchor_x = self.ptr_x;
        self.anchor_y = self.ptr_y;
        self.stroll = None;
        self.idle_since_move = 0.0;
        self.idle_rest_timer = 0.0;

        // Exact CatCursor `waiting` queue during Dash: queues up to 3 clicks and strikes right on arrival!
        if let Some(w) = self.waiting.as_mut() {
            w.push(side);
            if w.len() > 3 {
                w.remove(0);
            }
            return;
        }
        if self.dash.is_some() {
            self.rouse_for_click();
            self.waiting = Some(vec![side]);
            return;
        }

        self.rouse_for_click();
        self.enqueue_punch(side);
    }

    /// Fast athletic kick when clicking around the outer rim (`20px`) of a desktop ball!
    pub fn on_rim_kick(&mut self) {
        if self.is_dragging()
            || self.wheel.drag
            || self
                .active
                .map(|a| a.clip == ClipId::SpinFall && !a.demo)
                .unwrap_or(false)
        {
            return;
        }
        self.still_time = 0.0;
        self.anchor_x = self.ptr_x;
        self.anchor_y = self.ptr_y;
        self.stroll = None;
        self.idle_since_move = 0.0;
        self.idle_rest_timer = 0.0;
        self.rouse_for_click();
        self.punch = None;
        self.punch_q.clear();
        self.waiting = None;
        let dx = self.fx(self.ptr_x) - self.rx;
        let dz = self.fz(self.ptr_y) - self.rz;
        if dx.hypot(dz) > 6.0 {
            let aim = dx.atan2(dz);
            self.want = aim;
            self.yaw = aim;
        }
        self.start_one_shot(ClipId::RimKick, None, false, 0.08);
    }

    fn rouse_for_click(&mut self) {
        let was_special = self.sleeping
            || self.loading_pose_active
            || self.toy_kick_active
            || self.roll_active
            || self.idle_mode != ClipId::Idle
            || self.active.is_some();
        self.sleeping = false;
        self.loading_pose_active = false;
        self.toy_kick_active = false;
        self.idle_walk = None;
        self.lying_fd_anchor = None;
        self.roll_active = false;
        self.wheel.until = -1e9;
        self.wheel.pending = false;
        self.wheel.target_yaw = None;
        self.idle_mode = ClipId::Idle;
        self.active = None;
        if was_special {
            self.start_blend(0.13);
        }
    }

    fn enqueue_punch(&mut self, side: ActionSide) {
        let dx = self.fx(self.ptr_x) - self.rx;
        let dz = self.fz(self.ptr_y) - self.rz;
        if dx.hypot(dz) > 6.0 {
            let aim = dx.atan2(dz);
            self.want = aim;
            if self.speed < 25.0 {
                self.yaw = aim;
            }
        }
        if self.punch.is_none() {
            self.punch = Some(ActivePunch {
                side,
                t: 0.0,
                hit: false,
                chained: false,
                hx: None,
                hz: None,
                mv: None,
            });
            self.punch_q.clear();
            return;
        }
        if self.punch_q.len() < 3 {
            self.punch_q.push_back(side);
        } else {
            self.punch_q[2] = side;
        }
    }

    /// Wheel scroll (`dx, dy, t_ms`):
    /// - Vertical scroll (`|dy| >= |dx|`): ALWAYS turns to face the user (`yaw = 0.0`) first, then rolls.
    /// - Horizontal scroll (`|dx| > |dy|`): ALWAYS turns to face screen-right (`yaw = +PI/2`) first, then rolls.
    pub fn on_wheel(&mut self, dx: f64, dy: f64, t_ms: f64) {
        // Ignore wheel ticks during middle-drag, desktop/toy drag, active punch/kick, or SpinFall
        // so `wheel.pending` never lingers and fires a delayed ghost Roll seconds later!
        if self.wheel.drag
            || self.is_dragging()
            || self.punch.is_some()
            || self.waiting.is_some()
            || self
                .active
                .map(|a| matches!(a.clip, ClipId::SpinFall | ClipId::RimKick) && !a.demo)
                .unwrap_or(false)
        {
            return;
        }
        let is_vertical = dy.abs() >= dx.abs();
        let d = if is_vertical { dy } else { dx };
        if d == 0.0 || !d.is_finite() {
            return;
        }
        self.idle_rest_timer = 0.0;
        self.wheel.d += d.clamp(-600.0, 600.0);
        self.wheel.dir = d.signum();
        self.wheel.target_yaw = Some(if is_vertical { 0.0 } else { FRAC_PI_2 });
        if !self.roll_active && !self.wheel.pending {
            self.wheel.anchor_ptr = Some((self.ptr_x, self.ptr_y));
        }
        self.wheel.settle_t = 0.0;
        if !self.roll_active {
            self.wheel.pending = true;
        }
        let base_t = if t_ms.is_finite() {
            t_ms.max(self.clock_ms)
        } else {
            self.clock_ms
        };
        self.wheel.until = self.wheel.until.max(base_t + ROLL_QUIET * 1000.0);
    }

    /// Exact CatCursor `drag_roll(dx, dy, t_ms)`: forward somersault steered by smoothed middle-drag vector!
    pub fn on_middle_drag(&mut self, dir_dx: f64, dir_dy: f64, _t_ms: f64) {
        if !dir_dx.is_finite() || !dir_dy.is_finite() {
            return;
        }
        let dist = dir_dx.hypot(dir_dy);
        self.wheel.drag = true;
        self.wheel.pending = false;
        self.wheel.target_yaw = None;
        self.wheel.anchor_ptr = None;
        self.wheel.settle_t = 0.0;
        self.wheel.dir = 1.0;
        self.wheel.drag_dist += dist.min(600.0);
        if dist >= 1.0 {
            let wx = dir_dx / self.scale;
            let wz = dir_dy / (self.scale * self.se);
            let keep = (-dist / 14.0).exp();
            self.wheel.drag_vx = self.wheel.drag_vx * keep + wx;
            self.wheel.drag_vz = self.wheel.drag_vz * keep + wz;
            if self.wheel.drag_vx.hypot(self.wheel.drag_vz) > 2.5 {
                self.wheel.drag_yaw = Some(self.wheel.drag_vx.atan2(self.wheel.drag_vz));
            }
        }
        self.stroll = None;
        self.idle_walk = None;
        self.still_time = 0.0;
        self.anchor_x = self.ptr_x;
        self.anchor_y = self.ptr_y;
        self.pushed = 0.0;
        self.about = false;
        self.idle_since_move = 0.0;
        self.idle_rest_timer = 0.0;
        self.sleeping = false;
        self.loading_pose_active = false;
        self.toy_kick_active = false;
        self.punch = None;
        self.punch_q.clear();
        self.waiting = None;
        self.shake.reset();
        self.shake_info = ShakeRead::default();
        self.fired = None;
        self.hold = 0.0;
    }

    /// Exact CatCursor `end_drag_roll()`: finishes current somersault and lands cleanly upright!
    pub fn on_middle_up(&mut self) {
        if self.wheel.drag {
            self.wheel.drag = false;
            self.wheel.drag_dist = 0.0;
            self.wheel.drag_vx = 0.0;
            self.wheel.drag_vz = 0.0;
            self.wheel.drag_yaw = None;
            self.wheel.until = self.clock_ms;
        }
    }

    pub fn trigger_meow(&mut self, loud: f64) {
        self.meow_t = Some((0.0, loud));
        self.pending_events.push(BuddyEvent::Meow { loud });
    }

    pub fn trigger_demo(&mut self, clip: ClipId) {
        self.still_time = 0.0;
        self.sleeping = false;
        self.loading_pose_active = false;
        self.load_until = -1e9;
        self.toy_kick_active = false;
        self.idle_walk = None;
        self.lying_fd_anchor = None;
        self.roll_active = false;
        self.wheel.drag = false;
        self.wheel.until = -1e9;
        self.wheel.pending = false;
        self.wheel.target_yaw = None;
        self.wheel.demo = -1e9;
        self.grip = None;
        self.toy_push_target = None;
        self.punch = None;
        self.punch_q.clear();
        self.waiting = None;
        match clip {
            ClipId::Loading => {
                self.active = None;
                self.idle_mode = ClipId::Idle;
                self.load_until = self.clock_ms + 4000.0;
            }
            ClipId::PunchLeft => {
                self.active = None;
                self.idle_mode = ClipId::Idle;
                self.enqueue_punch(ActionSide::Left);
            }
            ClipId::PunchRight => {
                self.active = None;
                self.idle_mode = ClipId::Idle;
                self.enqueue_punch(ActionSide::Right);
            }
            ClipId::PunchBoth => {
                self.active = None;
                self.idle_mode = ClipId::Idle;
                self.enqueue_punch(ActionSide::Both);
            }
            ClipId::Sleep => {
                self.active = None;
                self.idle_mode = ClipId::Idle;
                self.sleeping = true;
                self.sleep_phase = 0.0;
                self.want = -0.46;
                self.yaw = -0.46;
                self.wake_anchor = Some((self.ptr_x, self.ptr_y));
                self.start_blend(0.45);
            }
            ClipId::Roll => {
                self.active = None;
                self.idle_mode = ClipId::Idle;
                self.wheel.dir = 1.0;
                self.wheel.rate = 1800.0;
                self.wheel.demo = self.clock_ms + 1600.0;
                self.wheel.until = self.wheel.demo;
            }
            ClipId::Meow => {
                self.trigger_meow(1.0);
            }
            _ => {
                let side = match clip {
                    ClipId::PunchLeft => Some(ActionSide::Left),
                    ClipId::PunchRight => Some(ActionSide::Right),
                    ClipId::PunchBoth => Some(ActionSide::Both),
                    _ => None,
                };
                self.start_one_shot(clip, side, true, 0.32);
            }
        }
    }

    fn start_one_shot(
        &mut self,
        clip: ClipId,
        side: Option<ActionSide>,
        demo: bool,
        blend_dur: f64,
    ) {
        let dur = self.clips.clip_duration(clip);
        let looped = demo && self.clips.clip_looped(clip) && !matches!(
            clip,
            ClipId::SpinFall | ClipId::GentleSpin | ClipId::ButtWiggle | ClipId::BellyFlutter | ClipId::IdleStretch | ClipId::IdleScratch | ClipId::PunchLeft | ClipId::PunchRight | ClipId::PunchBoth | ClipId::RimKick
        );
        self.active = Some(ActiveOneShot {
            clip,
            t: 0.0,
            dur: if looped { dur * 2.0 } else { dur },
            looped,
            hit_emitted: false,
            yawn_emitted: false,
            scratch_emitted: false,
            action_side: side,
            demo,
            hx: None,
            hz: None,
            sh_len: 40.0,
            far: 0.0,
            turn_to: match clip {
                ClipId::BellyFlutter => Some(0.0),
                ClipId::LieSide | ClipId::SnowAngel => Some(-0.46),
                _ => None,
            },
        });
        self.start_blend(blend_dur);
    }

    fn pick_shake_gently_clip(&mut self) -> ClipId {
        let r = self.rand01();
        if r < self.rules.shake_gently_wiggle_chance {
            ClipId::ButtWiggle
        } else if r < self.rules.shake_gently_wiggle_chance + self.rules.shake_gently_flutter_chance
        {
            ClipId::BellyFlutter
        } else {
            ClipId::GentleSpin
        }
    }

    fn pick_idle_variety_clip(&mut self) -> ClipId {
        const POOL: [ClipId; 6] = [
            ClipId::IdleSitTilt,
            ClipId::IdleHugKnees,
            ClipId::LieSide,
            ClipId::IdleProneKick,
            ClipId::IdleSitNod,
            ClipId::SnowAngel,
        ];
        let mut weights = self.rules.idle_weights;
        let cur_idx = POOL.iter().position(|&c| c == self.idle_mode);
        let other_sum: f64 = weights
            .iter()
            .enumerate()
            .filter(|&(i, _)| Some(i) != cur_idx)
            .map(|(_, &w)| w)
            .sum();
        if other_sum > 1e-6 {
            if let Some(ci) = cur_idx {
                weights[ci] = 0.0;
            }
        }
        let total: f64 = weights.iter().sum();
        if total <= 1e-6 {
            return ClipId::IdleSitTilt;
        }
        let mut r = self.rand01() * total;
        for (i, &w) in weights.iter().enumerate() {
            r -= w;
            if r <= 0.0 {
                return POOL[i];
            }
        }
        POOL[0]
    }

    #[inline]
    fn is_idle_action(clip: ClipId) -> bool {
        matches!(clip, ClipId::IdleStretch | ClipId::IdleScratch)
    }

    #[inline]
    fn is_lying_idle(clip: ClipId) -> bool {
        matches!(
            clip,
            ClipId::LieSide | ClipId::SnowAngel | ClipId::IdleProneKick | ClipId::Sleep
        )
    }

    fn schedule_next_idle_switch(&mut self) {
        let lo = self.rules.idle_switch_min;
        let hi = self.rules.idle_switch_max.max(lo + 0.5);
        self.idle_switch_timer = mix(lo, hi, self.rand01());
    }

    /// Computes a safe, in-bounds world-rig spot `(tx, tz, tyaw)` for an Idle pose:
    /// - Upright/seated/action poses use the standard `D_REACH` upper-right cursor spot.
    /// - Lying poses (`LieSide` / `IdleProneKick`) walk slightly further upper-right to their exact
    ///   cleared spot so the character walks there on foot and lies down IN-PLACE without sliding!
    fn spot_for_idle_clip(&self, clip: ClipId) -> (f64, f64, f64) {
        if self.multi_mode && !self.is_leader {
            // Rear followers stay centered at their own formation vertex so they never wander into
            // another character's space! (Multi-mode Leader uses the same walk-to-lie-spot as 1-char!)
            let (x0, z0) = if let Some(fd) = self.formation_drive {
                (self.fx(fd.x_px), self.fz(fd.y_px))
            } else {
                (self.rx, self.rz)
            };
            let (x, z) = self.clamp_rig_to_monitors(x0, z0);
            let tyaw = match clip {
                ClipId::LieSide | ClipId::SnowAngel | ClipId::Sleep => -0.46_f64,
                _ => {
                    let dx = self.fx(self.ptr_x) - x;
                    let dz = self.fz(self.ptr_y) - z;
                    if dx.hypot(dz) > 6.0 {
                        dx.atan2(dz)
                    } else {
                        HERO
                    }
                }
            };
            return (x, z, tyaw);
        }

        let px = self.fx(self.ptr_x);
        let pz = self.fz(self.ptr_y);
        let (bx, bz, base_yaw) = if self.multi_mode {
            if let Some(fd) = self.formation_drive {
                let fx = self.fx(fd.x_px);
                let fz = self.fz(fd.y_px);
                let dx = px - fx;
                let dz = pz - fz;
                let yaw = if dx.hypot(dz) > 6.0 {
                    dx.atan2(dz)
                } else {
                    HERO
                };
                (fx, fz, yaw)
            } else {
                let y = self.rest_yaw();
                (px - D_REACH * y.sin(), pz - D_REACH * y.cos(), y)
            }
        } else {
            let y = self.rest_yaw();
            (px - D_REACH * y.sin(), pz - D_REACH * y.cos(), y)
        };

        let (raw_x, raw_z, tyaw, min_clear) = match clip {
            ClipId::LieSide | ClipId::SnowAngel | ClipId::Sleep => {
                // Exact world displacement matching the cleared upper-right LieSide / SnowAngel / Sleep spot!
                let lyaw = -0.46_f64;
                let (sy, cy) = lyaw.sin_cos();
                let dx_loc = 29.8_f64;
                let dz_loc = -17.9_f64;
                let wx = dx_loc * cy + dz_loc * sy;
                let wz = -dx_loc * sy + dz_loc * cy;
                (bx + wx, bz + wz, lyaw, 58.0)
            }
            ClipId::IdleProneKick => {
                // Exact world displacement matching the old offset-pivot ProneKick clearance (`~+36.5, -15.8`)
                let (sy, cy) = base_yaw.sin_cos();
                let dx_loc = 10.3_f64;
                let dz_loc = -38.5_f64;
                let wx = dx_loc * cy + dz_loc * sy;
                let wz = -dx_loc * sy + dz_loc * cy;
                (bx + wx, bz + wz, base_yaw, 60.0)
            }
            _ => {
                let (rx, rz) = self.clamp_rig_to_monitors(bx, bz);
                return (rx, rz, base_yaw);
            }
        };

        let (mut x, mut z) = if !self.monitors.is_empty() {
            self.clamp_rig_to_monitors(raw_x, raw_z)
        } else {
            let mx = 52.0;
            let mz = 58.0 / self.se;
            let max_rx = (self.fx(self.bounds_w) - mx).max(mx);
            let max_rz = (self.fz(self.bounds_h) - mz).max(mz);
            (raw_x.clamp(mx, max_rx), raw_z.clamp(mz, max_rz))
        };

        // If clamping near an outer monitor edge pulled the spot too close to the cursor,
        // ALWAYS nudge away toward the active monitor center (never back into the outer wall!)
        let cd = (x - px).hypot(z - pz);
        if cd < min_clear {
            let (cx, cz) = if let Some(m) = self
                .monitors
                .iter()
                .find(|m| m.contains(self.ptr_x, self.ptr_y))
                .or_else(|| self.monitors.first())
            {
                let (mcx, mcy) = m.center();
                (self.fx(mcx), self.fz(mcy))
            } else {
                (self.fx(self.bounds_w) * 0.5, self.fz(self.bounds_h) * 0.5)
            };
            let dl = (cx - px).hypot(cz - pz);
            let (ux, uz) = if dl > 1.0 {
                ((cx - px) / dl, (cz - pz) / dl)
            } else if cd > 1.0 {
                ((x - px) / cd, (z - pz) / cd)
            } else {
                (1.0, 0.0)
            };
            let nx = px + ux * min_clear;
            let nz = pz + uz * min_clear;
            if !self.monitors.is_empty() {
                let (rx, rz) = self.clamp_rig_to_monitors(nx, nz);
                x = rx;
                z = rz;
            } else {
                let mx = 52.0;
                let mz = 58.0 / self.se;
                x = nx.clamp(mx, (self.fx(self.bounds_w) - mx).max(mx));
                z = nz.clamp(mz, (self.fz(self.bounds_h) - mz).max(mz));
            }
        }
        (x, z, tyaw)
    }

    /// Commits directly into `next_clip` once already standing/oriented at its spot.
    fn enter_idle_clip_in_place(&mut self, next_clip: ClipId) {
        match next_clip {
            ClipId::IdleStretch | ClipId::IdleScratch => {
                self.idle_mode = ClipId::Idle;
                self.start_one_shot(next_clip, None, false, 0.28);
            }
            ClipId::Sleep => {
                self.active = None;
                self.idle_mode = ClipId::Idle;
                self.sleeping = true;
                self.sleep_phase = 0.0;
                self.wake_anchor = Some((self.ptr_x, self.ptr_y));
                self.start_blend(0.55);
            }
            _ => {
                let blend_dur = if Self::is_lying_idle(next_clip) {
                    0.44
                } else {
                    0.42
                };
                self.idle_mode = next_clip;
                self.idle_phase = 0.0;
                self.schedule_next_idle_switch();
                self.start_blend(blend_dur);
            }
        }
    }

    /// 방안 2 transition router: if switching into or out of a lying pose (`LieSide` / `IdleProneKick`)
    /// requires repositioning or pivoting, smoothly stand up IN-PLACE first, WALK on foot (`Gait::Walk`)
    /// to the destination spot, pivot feet to the target angle, and THEN enter `next_clip` IN-PLACE!
    fn begin_idle_transition(&mut self, next_clip: ClipId) {
        let (tx, tz, tyaw) = self.spot_for_idle_clip(next_clip);
        let dist = (tx - self.rx).hypot(tz - self.rz);
        let ang_err = wrap(tyaw - self.yaw).abs();
        let was_lying = Self::is_lying_idle(self.idle_mode);
        let was_sitting = matches!(
            self.idle_mode,
            ClipId::IdleSitTilt | ClipId::IdleSitNod | ClipId::IdleHugKnees
        );
        let need_walk = dist > 7.5 || (Self::is_lying_idle(next_clip) && ang_err > 0.14);

        if need_walk {
            if self.multi_mode && self.is_leader {
                self.lying_fd_anchor = self.formation_drive.map(|fd| (fd.x_px, fd.y_px));
            }
            let wait = if was_lying {
                0.30
            } else if was_sitting {
                0.22
            } else {
                0.0
            };
            if self.idle_mode != ClipId::Idle {
                self.idle_mode = ClipId::Idle;
                self.idle_phase = 0.0;
                self.start_blend(if was_lying { 0.30 } else { 0.22 });
            }
            self.stroll = None;
            self.idle_walk = Some(IdleWalkTarget {
                x: tx,
                z: tz,
                yaw: tyaw,
                next_clip,
                stand_wait: wait,
                turning: dist <= 7.5,
            });
        } else {
            if self.multi_mode && self.is_leader {
                if Self::is_lying_idle(next_clip) {
                    self.lying_fd_anchor = self.formation_drive.map(|fd| (fd.x_px, fd.y_px));
                } else {
                    self.lying_fd_anchor = None;
                }
            }
            self.idle_walk = None;
            self.enter_idle_clip_in_place(next_clip);
        }
    }

    /// Public helper used by smoke tests & visual audit to verify exact walked-to lie-spot coordinates.
    pub fn debug_spot_for_idle(&self, clip: ClipId) -> (f64, f64, f64) {
        let (rx, rz, yaw) = self.spot_for_idle_clip(clip);
        (self.sx(rx), self.sy(rz), yaw)
    }

    /// Unconditionally stable substepped critically-damped yaw spring (`h <= 0.005s`),
    /// preventing explicit-Euler oscillation (`1 - 2*wn*dt < 0`) during `idle_walk` & `ToyKick`!
    fn step_yaw_spring(&mut self, dt: f64, wn: f64, max_v: f64) {
        let n_sub = ((dt / 0.005).ceil() as usize).max(1);
        let h = dt / n_sub as f64;
        for _ in 0..n_sub {
            let mut e = wrap(self.want - self.yaw);
            if e.abs() > 2.6 && self.turn_sign == 0.0 {
                self.turn_sign = if self.yaw.sin() > 0.0 { -1.0 } else { 1.0 };
            }
            if e.abs() > 2.4 && self.turn_sign != 0.0 && sign_nz(e) != self.turn_sign {
                e += TAU * self.turn_sign;
            } else {
                self.turn_sign = if e.abs() > 0.6 { sign_nz(e) } else { 0.0 };
            }
            let a = wn * wn * e - 2.0 * wn * self.yaw_v;
            self.yaw_v = (self.yaw_v + a * h).clamp(-max_v, max_v);
            self.yaw = wrap(self.yaw + self.yaw_v * h);
        }
    }

    /// Exact CatCursor `move_root`: unlimited-speed exponential tow at `D_REACH = 41.8`,
    /// pointer-velocity look-ahead turning, gentle push-back/sidestep inside `D_REACH`,
    /// and circular sideways orbit (`stroll`) around the cursor before Idle!
    fn move_root(&mut self, h: f64, target_h: (f64, f64), vp: (f64, f64)) {
        // Non-drag wheel scroll: rotate facing direction STRICTLY IN-PLACE (zero position drift!)
        // while cursor stays still, and smoothly turn back in-place during `wheel.settle_t`!
        let wheel_in_place = self.is_wheel_in_place();
        let wheel_still_in_place = wheel_in_place
            && self
                .wheel
                .anchor_ptr
                .map(|(ax, ay)| (self.ptr_x - ax).hypot(self.ptr_y - ay) <= 6.0)
                .unwrap_or(self.wheel.settle_t > 0.0);
        if wheel_still_in_place {
            if let Some(wyaw) = (self.roll_active || self.wheel.pending)
                .then_some(self.wheel.target_yaw)
                .flatten()
            {
                self.want = wyaw;
            } else {
                let cx = self.fx(self.ptr_x) - self.rx;
                let cz = self.fz(self.ptr_y) - self.rz;
                if cx.hypot(cz) > 6.0 {
                    self.want = cx.atan2(cz);
                }
            }
            let turn_wn = TURN_WN * 1.15;
            let turn_max = TURN_MAX * 1.15;
            let mut e = wrap(self.want - self.yaw);
            if e.abs() > 2.6 && self.turn_sign == 0.0 {
                self.turn_sign = if self.yaw.sin() > 0.0 { -1.0 } else { 1.0 };
            }
            if e.abs() > 2.4 && self.turn_sign != 0.0 && sign_nz(e) != self.turn_sign {
                e += TAU * self.turn_sign;
            } else {
                self.turn_sign = if e.abs() > 0.6 { sign_nz(e) } else { 0.0 };
            }
            let a = turn_wn * turn_wn * e - 2.0 * turn_wn * self.yaw_v;
            self.yaw_v = (self.yaw_v + a * h).clamp(-turn_max, turn_max);
            self.yaw = wrap(self.yaw + self.yaw_v * h);
            self.dash = None;
            self.vx = 0.0;
            self.vz = 0.0;
            return;
        }

        if let Some(fd) = self.formation_drive {
            let ftx = self.fx(fd.x_px);
            let ftz = self.fz(fd.y_px);
            let gx = ftx - self.rx;
            let gz = ftz - self.rz;
            let gd = gx.hypot(gz);

            if let Some(dyaw) = self.wheel.drag.then_some(self.wheel.drag_yaw).flatten() {
                self.want = dyaw;
            } else if let Some(wyaw) = (self.roll_active || self.wheel.pending)
                .then_some(self.wheel.target_yaw)
                .flatten()
            {
                self.want = wyaw;
            } else if !fd.walk_only && self.vx.hypot(self.vz) > 45.0 && gd > 6.0 {
                self.want = self.vx.atan2(self.vz);
            } else if gd > 3.0 {
                self.want = gx.atan2(gz);
            } else {
                let cx = self.fx(self.ptr_x) - self.rx;
                let cz = self.fz(self.ptr_y) - self.rz;
                if cx.hypot(cz) > 6.0 {
                    self.want = cx.atan2(cz);
                }
            }

            let turn_wn = if self.wheel.pending {
                TURN_WN * 1.15
            } else if fd.walk_only {
                TURN_WN * 0.62
            } else {
                TURN_WN * 0.85
            };
            let turn_max = if self.wheel.pending {
                TURN_MAX * 1.15
            } else if fd.walk_only {
                TURN_MAX * 0.60
            } else {
                TURN_MAX * 0.85
            };
            let mut e = wrap(self.want - self.yaw);
            if e.abs() > 2.6 && self.turn_sign == 0.0 {
                self.turn_sign = if self.yaw.sin() > 0.0 { -1.0 } else { 1.0 };
            }
            if e.abs() > 2.4 && self.turn_sign != 0.0 && sign_nz(e) != self.turn_sign {
                e += TAU * self.turn_sign;
            } else {
                self.turn_sign = if e.abs() > 0.6 { sign_nz(e) } else { 0.0 };
            }
            let a = turn_wn * turn_wn * e - 2.0 * turn_wn * self.yaw_v;
            self.yaw_v = (self.yaw_v + a * h).clamp(-turn_max, turn_max);
            self.yaw = wrap(self.yaw + self.yaw_v * h);

            let ox = self.rx;
            let oz = self.rz;
            let max_spd = fd.max_speed.max(24.0);
            if !fd.walk_only {
                // Responsive straight-line exponential tow + silky turn-aware velocity damping:
                // - Straight chase (`cos_turn ≈ +1`): `tau = 0.016s` (crisp, zero straight-line lag!)
                // - Sharp 90°..180° U-turn (`cos_turn <= 0`): `tau` smoothly rises up to `0.175s`
                //   so followers decelerate smoothly and carve a soft damped U-turn arc instead of
                //   reversing 180° in a single frame.
                let (des_vx, des_vz) = if gd <= 0.6 {
                    (0.0, 0.0)
                } else if fd.follow_tau > 0.02 {
                    // Scale-invariant Hooke's-law elastic follow: `v_px = gd_px / follow_tau`,
                    // so moving fast stretches rear followers proportionally (`stretch ≈ V * follow_tau`)!
                    let spring_spd = gd * (1.0 - (-h / fd.follow_tau).exp()) / h;
                    let des_spd = spring_spd.min(max_spd);
                    (gx / gd * des_spd, gz / gd * des_spd)
                } else {
                    let nx = (gd * (-h / 0.014).exp()).min(10.0);
                    let step_d = (gd - nx).min(max_spd * h);
                    let des_spd = step_d / h;
                    (gx / gd * des_spd, gz / gd * des_spd)
                };

                let cur_spd = self.vx.hypot(self.vz);
                let des_spd = des_vx.hypot(des_vz);
                let turn_amt = if cur_spd > 28.0 && des_spd > 20.0 {
                    let cos_t = ((self.vx * des_vx + self.vz * des_vz) / (cur_spd * des_spd))
                        .clamp(-1.0, 1.0);
                    ((1.0 - cos_t) * 0.5).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                // Combine two smooth, orthogonal velocity-damping regimes:
                // 1) Turn damping (`tau_turn` up to `0.185s` on 45°..180° sharp U-turns)
                // 2) Acceleration inertia (`fd.accel_tau` ONLY while accelerating `des_spd > cur_spd`)
                //    so rear followers naturally & progressively stretch when the mouse accelerates,
                //    while braking/decelerating remains crisp with zero overshoot!
                let near_k = ss(4.0, 22.0, gd);
                let turn_k = ss(0.08, 1.0, turn_amt).powf(1.2) * near_k;
                let tau_turn = if turn_k <= 1e-4 {
                    0.0
                } else {
                    mix(0.012, 0.185, turn_k)
                };
                let tau_acc = if fd.accel_tau > 1e-4 && des_spd > cur_spd + 1.0 {
                    fd.accel_tau * near_k
                } else {
                    0.0
                };
                let tau_eff = tau_turn.max(tau_acc);
                let alpha = if tau_eff <= 1e-4 {
                    1.0
                } else {
                    1.0 - (-h / tau_eff).exp()
                };

                let mut nvx = self.vx + (des_vx - self.vx) * alpha;
                let mut nvz = self.vz + (des_vz - self.vz) * alpha;
                let nspd = nvx.hypot(nvz);
                if nspd > max_spd {
                    let k = max_spd / nspd;
                    nvx *= k;
                    nvz *= k;
                }
                if gd <= 0.6 && nspd < 18.0 {
                    self.rx = ftx;
                    self.rz = ftz;
                } else {
                    self.rx += nvx * h;
                    self.rz += nvz * h;
                }
            } else {
                let (dvx, dvz) = if gd <= 1.2 {
                    (0.0, 0.0)
                } else {
                    let ramp = (gd / fd.slow_radius.max(12.0)).clamp(0.0, 1.0);
                    // Only gate forward speed on heading alignment when comfortably away from target (`gd > 6.0`),
                    // so final 1..6 rig units NEVER stall or deadlock before Idle!
                    let align = if gd <= 6.0 {
                        1.0
                    } else {
                        ss(-0.20, 0.55, wrap(self.want - self.yaw).cos())
                    };
                    let min_creep = 32.0 * ss(1.0, 4.5, gd) * align;
                    let spd = (max_spd * ramp * align).max(min_creep);
                    (gx / gd * spd, gz / gd * spd)
                };

                let ddx = dvx - self.vx;
                let ddz = dvz - self.vz;
                let ddl = ddx.hypot(ddz);
                let max_dv = fd.accel.max(80.0) * h;
                let mut nvx = if ddl > max_dv {
                    self.vx + ddx / ddl * max_dv
                } else {
                    dvx
                };
                let mut nvz = if ddl > max_dv {
                    self.vz + ddz / ddl * max_dv
                } else {
                    dvz
                };
                let nspd = nvx.hypot(nvz);
                if nspd > max_spd {
                    let k = max_spd / nspd;
                    nvx *= k;
                    nvz *= k;
                }

                let step_x = nvx * h;
                let step_z = nvz * h;
                let step_l = step_x.hypot(step_z);
                if gd > 0.0 && step_l >= gd && dvx.hypot(dvz) <= nspd + 5.0 {
                    self.rx = ftx;
                    self.rz = ftz;
                } else {
                    self.rx += step_x;
                    self.rz += step_z;
                }
            }
            self.dash = None;
            let (cx, cz) = self.clamp_rig_to_monitors(self.rx, self.rz);
            self.rx = cx;
            self.rz = cz;
            self.vx = (self.rx - ox) / h;
            self.vz = (self.rz - oz) / h;
            return;
        }

        let mut dx = target_h.0 - self.rx;
        let mut dz = target_h.1 - self.rz;
        let mut d = dx.hypot(dz).max(1e-6);
        let ps = vp.0.hypot(vp.1 * self.depth_k);

        if !self.about && self.pushed > 7.0 && ps > 110.0 && self.hold == 0.0 && self.stroll.is_none() {
            self.about = true;
        }
        if self.about
            && (ps < 70.0
                || self.hold > 0.0
                || (dx * vp.0 + dz * vp.1) > 0.3 * D_REACH * vp.0.hypot(vp.1))
        {
            self.about = false;
        }

        let lead = mix(LEAD_MIN, LEAD_MAX, ss(150.0, 420.0, ps)) * (1.0 - self.hold);
        let mut lx = vp.0 * lead;
        let mut lz = vp.1 * lead;
        let ll = lx.hypot(lz);
        let lm = 1.6 * D_REACH;
        if ll > lm {
            lx *= lm / ll;
            lz *= lm / ll;
        }
        let ax = dx + lx;
        let az = dz + lz;

        if let Some(dyaw) = self.wheel.drag.then_some(self.wheel.drag_yaw).flatten() {
            self.want = dyaw;
        } else if let Some(wyaw) = (self.roll_active || self.wheel.pending)
            .then_some(self.wheel.target_yaw)
            .flatten()
        {
            self.want = wyaw;
        } else if let Some(st) = self.stroll {
            self.want = wrap(self.want + wrap(st.to - self.want).clamp(-st.w * h, st.w * h));
        } else if self.grip.map(|g| g.on).unwrap_or(false) {
            if d > 4.0 {
                self.want = dx.atan2(dz);
            }
        } else if self.about {
            self.want = vp.0.atan2(vp.1);
        } else if self.hold < 0.3 && ax.hypot(az) > mix(0.45, 0.2, ss(150.0, 420.0, ps)) * D_REACH {
            self.want = ax.atan2(az);
        }

        let turn_wn = if self.wheel.pending {
            TURN_WN * 1.15
        } else {
            TURN_WN
        };
        let turn_max = if self.wheel.pending {
            TURN_MAX * 1.15
        } else {
            TURN_MAX
        };
        let mut e = wrap(self.want - self.yaw);
        if e.abs() > 2.6 && self.turn_sign == 0.0 {
            self.turn_sign = if self.yaw.sin() > 0.0 { -1.0 } else { 1.0 };
        }
        if e.abs() > 2.4 && self.turn_sign != 0.0 && sign_nz(e) != self.turn_sign {
            e += TAU * self.turn_sign;
        } else {
            self.turn_sign = if e.abs() > 0.6 { sign_nz(e) } else { 0.0 };
        }
        let a = turn_wn * turn_wn * e - 2.0 * turn_wn * self.yaw_v;
        self.yaw_v = (self.yaw_v + a * h).clamp(-turn_max, turn_max);
        self.yaw = wrap(self.yaw + self.yaw_v * h);

        let is_toy_push = self.grip.map(|g| g.on && g.h > 4.0).unwrap_or(false);
        let reach = if is_toy_push { TOY_PUSH_REACH } else { D_REACH };

        let ox = self.rx;
        let oz = self.rz;
        if self.stroll.is_some() {
            // Exact CatCursor pre-Idle circular sidestep orbit around the cursor at radius D_REACH!
            let gx = target_h.0 - D_REACH * self.yaw.sin() - self.rx;
            let gz = target_h.1 - D_REACH * self.yaw.cos() - self.rz;
            let k = (700.0 * h / gx.hypot(gz).max(1e-9)).min(1.0);
            self.rx += gx * k;
            self.rz += gz * k;
        } else if d > reach {
            let ex = d - reach;
            let nx = if let Some(dsh) = self.dash.as_mut() {
                dsh.max = dsh.max.max(ex / 0.35);
                dsh.v = (dsh.v + dsh.max / 0.07 * h)
                    .min(dsh.max)
                    .min(ex / 0.055 + 40.0);
                let rem = (ex - dsh.v * h).max(0.0);
                if rem < 5.0 {
                    self.dash = None;
                }
                rem
            } else {
                (ex * (-h / TOW).exp()).min(TOW_MAX)
            };
            self.rx += dx / d * (ex - nx);
            self.rz += dz / d * (ex - nx);
        } else {
            self.dash = None;
        }

        if self.stroll.is_none() && self.dash.is_none() && !wheel_in_place {
            dx = target_h.0 - self.rx;
            dz = target_h.1 - self.rz;
            d = dx.hypot(dz).max(1e-6);
            let (sy, cy) = self.yaw.sin_cos();
            let al = if d < 0.45 * reach {
                1.0
            } else {
                ss(-0.1, 0.7, (dx * sy + dz * cy) / d)
            };
            let gx = dx - reach * sy;
            let gz = dz - reach * cy;
            let gl = gx.hypot(gz);
            let cap = BACK_SPEED
                * (gl / gx.hypot(gz * self.depth_k).max(1e-9))
                * al
                * (1.0 - 0.92 * ss(260.0, 700.0, ps))
                * (if d < reach + 0.5 { 1.0 } else { 0.4 })
                * (if self.about { 0.15 } else { 1.0 });
            let skip = ss(4.0, 13.0, self.pushed) * (1.0 - ss(95.0, 125.0, ps));
            let f = vp.0 * sy + vp.1 * cy;
            let st = (1.0 - 0.85 * skip * ss(4.0, 25.0, -f))
                * (gl * (1.0 - (-h / BACK_LAG).exp())).min(cap * h);
            if gl > 1e-6 {
                self.rx += gx / gl * st;
                self.rz += gz / gl * st;
            }
            if f < -4.0 && !self.wheel.drag && !self.grip.map(|g| g.on && g.h > 4.0).unwrap_or(false) {
                self.pushed = (self.pushed - f * h * sy.hypot(cy * self.depth_k)).min(60.0);
                let sd = vp.0 * cy - vp.1 * sy;
                let cond = if sd.abs() > 0.3 * ps {
                    self.pushed < 10.0
                } else {
                    self.push_side == 0.0
                };
                if cond {
                    self.push_side = if sd.abs() > 0.3 * ps {
                        if sd > 0.0 { -1.0 } else { 1.0 }
                    } else if sy > 0.0 {
                        1.0
                    } else {
                        -1.0
                    };
                }
                let k = (5.5 * skip * -f).min(430.0) * h;
                self.rx += cy * k * self.push_side;
                self.rz -= sy * k * self.push_side;
            } else {
                self.pushed = (self.pushed - 40.0 * h - f.max(0.0) * h).max(0.0);
                if self.pushed == 0.0 {
                    self.push_side = 0.0;
                }
            }
        }
        let (cx, cz) = self.clamp_rig_to_monitors(self.rx, self.rz);
        self.rx = cx;
        self.rz = cz;
        self.vx = (self.rx - ox) / h;
        self.vz = (self.rz - oz) / h;
    }

    /// Exact CatCursor gait phase matcher (bipedal port over `[FootId::L, FootId::R]`):
    /// picks the stride phase `t in [0, 1)` of the incoming gait that best matches current foot positions!
    fn match_phase(&self, g: Gait) -> f64 {
        let clip = match g {
            Gait::Walk => ClipId::Walk,
            Gait::Run => ClipId::Run,
            Gait::Fly => ClipId::Fly,
            Gait::Idle => return 0.0,
        };
        let mut best = 0.0;
        let mut bd = 1e9;
        let (s, c) = self.yaw.sin_cos();
        for i in 0..24 {
            let t = i as f64 / 24.0;
            let p = self.clips.pose(clip, t, 0.0);
            let mut d = 0.0;
            for (idx, fid) in [FootId::L, FootId::R].into_iter().enumerate() {
                let f = &self.feet[idx];
                if !f.init {
                    return 0.0;
                }
                let x = f.x - self.rx;
                let z = f.z - self.rz;
                let lz = x * s + z * c;
                let lp = p.foot(fid);
                d += (lz - lp.z).powi(2) + 2.0 * (f.y - lp.y).powi(2);
            }
            if d < bd {
                bd = d;
                best = t;
            }
        }
        best
    }

    /// Exact CatCursor secondary head/ear/tail inertia (`LagState`) + cursor gaze (`LookState`)!
    fn secondary(&mut self, p: &mut Pose, dt: f64, vp: (f64, f64), px: f64, pz: f64) {
        let free = self.active.is_none()
            && !self.sleeping
            && !self.roll_active
            && !self.toy_kick_active
            && !self.loading_pose_active
            && self.idle_mode == ClipId::Idle;
        let want_w = if free {
            1.0
        } else if self.loading_pose_active
            || matches!(
                self.idle_mode,
                ClipId::IdleSitTilt | ClipId::IdleSitNod | ClipId::IdleHugKnees
            )
        {
            0.25
        } else {
            0.0
        };
        self.look.w += (want_w - self.look.w) * (1.0 - (-dt / 0.09).exp());

        let h = dt * 0.25;
        for _ in 0..4 {
            let k_v = 1.0 - (-h / 0.03).exp();
            self.lag.vx += (self.vx - self.lag.vx) * k_v;
            self.lag.vz += (self.vz - self.lag.vz) * k_v;
            self.lag.ax += ((self.lag.vx - self.lag.tx) * 300.0 - self.lag.ax * 17.0) * h;
            self.lag.az += ((self.lag.vz - self.lag.tz) * 300.0 - self.lag.az * 17.0) * h;
            self.lag.tx += self.lag.ax * h;
            self.lag.tz += self.lag.az * h;
            self.tail_v +=
                ((self.yaw_v.clamp(-9.0, 9.0) * 0.075 - self.tail_x) * 210.0 - self.tail_v * 13.0)
                    * h;
            self.tail_x += self.tail_v * h;
        }

        let (s, c) = self.yaw.sin_cos();
        let ex = self.lag.tx - self.lag.vx;
        let ez = self.lag.tz - self.lag.vz;
        let w = self.look.w;
        let f = soft((ex * s + ez * c) * 0.02, 6.0) * w;
        let sd = soft((ex * c - ez * s) * 0.016, 4.0) * w;
        p.pelvis.z += f * 0.4;
        p.chest.z += f * 0.8;
        p.head.z += f * 1.35;
        p.head.y -= f.abs() * 0.3;
        p.chest.y -= f.abs() * 0.15;
        p.head.pitch += f * 0.022;
        p.pelvis.x += sd * 0.3;
        p.chest.x += sd * 0.6;
        p.head.x += sd * 1.1;
        p.head.roll -= sd * 0.02;
        p.ear_l.pitch += (-f).max(0.0) * 0.025;
        p.ear_r.pitch += (-f).max(0.0) * 0.025;

        // Smooth aerodynamic ear & tail wind-drag inertia during Run & Fly (with natural start/stop trail!)
        let fwd_spd = (self.vx * s + self.vz * c).max(0.0);
        let target_drag = match self.gait {
            Gait::Fly => ss(90.0, 320.0, fwd_spd).max(0.75),
            Gait::Run => ss(120.0, 420.0, fwd_spd).max(0.55),
            _ => ss(180.0, 460.0, fwd_spd) * 0.45,
        };
        let drag_tau = if target_drag > self.wind_drag { 0.075 } else { 0.14 };
        self.wind_drag += (target_drag - self.wind_drag) * (1.0 - (-dt / drag_tau).exp());
        let wd = self.wind_drag * w;
        if wd > 0.005 {
            p.ear_l.pitch += wd * 0.34;
            p.ear_r.pitch += wd * 0.34;
            p.ear_l.splay += wd * 0.12;
            p.ear_r.splay += wd * 0.12;
            p.tail.lift -= wd * 0.24;
            p.tail.curl_up -= wd * 0.28;
        }

        let q = soft(self.tail_x, 0.75) * w;
        p.tail.side -= q * 0.6;
        p.tail.curl_side -= q * 1.5;
        p.tail.curl_up += soft(f * 0.05, 0.3);

        let gx = px + vp.0 * LOOK_AHEAD - self.rx;
        let gz = pz + vp.1 * LOOK_AHEAD - self.rz;
        let gd = gx.hypot(gz);
        let (mut ty, mut tx, mut tv) = (0.0, 0.0, 0.0);
        if free && gd > 0.5 * D_REACH {
            let a = wrap(gx.atan2(gz) - self.yaw);
            ty = a.clamp(-0.85, 0.85) * if a.abs() > 2.6 { 0.3 } else { 1.0 };
            tx = (a * 1.4).clamp(-1.0, 1.0);
            tv = -((D_REACH - gd) / D_REACH).clamp(0.0, 0.6)
                - 0.35 * if self.punch.is_some() { 1.0 } else { 0.0 };
        }
        let kq = 1.0 - (-dt / 0.055).exp();
        self.look.yaw += (ty * 0.8 - self.look.yaw) * kq;
        self.look.ex += (tx - self.look.ex) * kq;
        self.look.ey += (tv - self.look.ey) * kq;
        p.head.yaw += self.look.yaw * w;
        p.head.roll -= self.look.yaw * 0.12 * w;
        p.eyes.look_x = (p.eyes.look_x + self.look.ex * w).clamp(-1.0, 1.0);
        p.eyes.look_y = (p.eyes.look_y + self.look.ey * w).clamp(-1.0, 1.0);
    }

    /// Exact bipedal port of CatCursor's world-pinned stepping feet (`place_feet`):
    /// passively tracks world feet during `Walk`/`Run`/`Fly` (so `match_phase` stays accurate!),
    /// and steps cleanly during `Stroll` / standing turns!
    fn place_feet(&mut self, p: &mut Pose, dt: f64, pinned: bool, lift: f64) {
        let y = self.yaw + p.root.yaw;
        let (s, c) = y.sin_cos();
        let ox = self.rx + p.root.x;
        let oz = self.rz + p.root.z;
        let airborne = lift > 1.2 || !pinned;

        if airborne {
            for (idx, fid) in [FootId::L, FootId::R].into_iter().enumerate() {
                let b = p.foot(fid);
                let bx = ox + b.x * c + b.z * s;
                let bz = oz - b.x * s + b.z * c;
                let f = &mut self.feet[idx];
                f.init = true;
                f.x = bx;
                f.z = bz;
                f.y = b.y;
                f.bx = bx;
                f.bz = bz;
                f.rx = 0.0;
                f.rz = 0.0;
                f.h = 0.0;
                f.curl = b.curl;
                f.step = None;
                f.down = b.y <= 0.9;
            }
            return;
        }

        let mut busy_count = self
            .feet
            .iter()
            .filter(|f| f.init && f.step.is_some())
            .count();
        let calm_feet = self.speed < 14.0 && self.yaw_v.abs() < 0.6;
        let v_foot = self.vx.hypot(self.vz * self.depth_k) + self.yaw_v.abs() * 20.0;
        let dur = (0.17 - v_foot * 0.0002).clamp(0.09, 0.17);
        let mut candidates: Vec<(f64, usize)> = Vec::with_capacity(2);

        for (idx, fid) in [FootId::L, FootId::R].into_iter().enumerate() {
            let b = p.foot(fid);
            let bx = ox + b.x * c + b.z * s;
            let bz = oz - b.x * s + b.z * c;
            let f = &mut self.feet[idx];
            if !f.init {
                *f = FootState {
                    init: true,
                    x: bx,
                    z: bz,
                    y: b.y,
                    bx,
                    bz,
                    rx: 0.0,
                    rz: 0.0,
                    h: 0.0,
                    curl: b.curl,
                    step: None,
                    down: true,
                };
            }
            f.bx = bx;
            f.bz = bz;
            f.curl = b.curl;
            if b.y > 0.9 {
                f.step = None;
                f.down = false;
                let k = (-dt / 0.04).exp();
                f.rx *= k;
                f.rz *= k;
                f.h *= k;
            } else if let Some(mut q) = f.step {
                q.u = (q.u + dt / q.dur).min(1.0);
                let e = ss(0.0, 1.0, q.u);
                let k = if q.tx.is_none() {
                    1.0
                } else {
                    1.0 - ss(0.35, 0.7, q.u)
                };
                let gx = bx + (self.vx * q.dur * 0.6).clamp(-14.0, 14.0);
                let gz = bz + (self.vz * q.dur * 0.6).clamp(-14.0, 14.0);
                let tx = match q.tx {
                    Some(old) if k < 1.0 => mix(old, gx, k),
                    _ => gx,
                };
                let tz = match q.tz {
                    Some(old) if k < 1.0 => mix(old, gz, k),
                    _ => gz,
                };
                q.tx = Some(tx);
                q.tz = Some(tz);
                f.rx = mix(q.x, tx, e) - bx;
                f.rz = mix(q.z, tz, e) - bz;
                f.h = q.h * (PI * q.u).sin();
                f.curl = f.curl.max(0.5 * (PI * q.u).sin());
                if q.u >= 1.0 {
                    f.step = None;
                    f.down = true;
                    f.h = 0.0;
                } else {
                    f.step = Some(q);
                }
            } else {
                if !f.down {
                    f.down = true;
                } else {
                    f.rx = f.x - bx;
                    f.rz = f.z - bz;
                }
                f.h *= (-dt / 0.03).exp();
                candidates.push((f.rx.hypot(f.rz * self.depth_k), idx));
            }
        }

        candidates.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let thr = if calm_feet { SETTLE_AT } else { STEP_AT };
        for (d, idx) in candidates {
            let other_busy = self.feet[1 - idx].step.is_some();
            if !(d > STEP_MAX || (d > thr && busy_count < 1 && !other_busy)) {
                continue;
            }
            let f = &mut self.feet[idx];
            f.step = Some(FootStep {
                u: 0.0,
                dur: if d > STEP_MAX { dur * 0.75 } else { dur },
                x: f.x,
                z: f.z,
                h: (3.0 + d * 0.35).clamp(3.0, 8.0),
                tx: None,
                tz: None,
            });
            busy_count += 1;
        }

        for (idx, fid) in [FootId::L, FootId::R].into_iter().enumerate() {
            let f = &mut self.feet[idx];
            let x = f.bx + f.rx;
            let z = f.bz + f.rz;
            let b = p.foot_mut(fid);
            f.x = x;
            f.z = z;
            f.y = b.y + f.h;
            let dx = x - ox;
            let dz = z - oz;
            b.x = dx * c - dz * s;
            b.z = dx * s + dz * c;
            b.y = f.y;
            b.curl = f.curl;
        }
    }

    /// Exact CatCursor hand target-lock ported to bipedal arms:
    /// - During `GripState` (drag / toy push): locks BOTH hands directly onto cursor/toy `(hp_x, hp_z)`!
    /// - During `ActivePunch`: locks striking hand(s) directly onto exact clicked coordinates `(hx, hz)`
    ///   with smooth impact envelope + chest follow-through (`part = 0.25 / n`)!
    fn apply_hand_targets(&mut self, p: &mut Pose, t_pt_x: f64, t_pt_z: f64) {
        let y = self.yaw + p.root.yaw;
        let (s, c) = y.sin_cos();
        let ox = self.rx + p.root.x;
        let oz = self.rz + p.root.z;

        if let Some(g) = self.grip.as_mut() {
            if g.g > 0.02 && self.punch.is_none() {
                let w = g.g;
                let (si, cc) = self.yaw.sin_cos();
                let reach = if g.h > 4.0 { TOY_PUSH_REACH } else { D_REACH };
                let mut ex = t_pt_x - (self.rx + reach * si);
                let mut ez = t_pt_z - (self.rz + reach * cc);
                let el = ex.hypot(ez);
                if el > 26.0 {
                    ex *= 26.0 / el;
                    ez *= 26.0 / el;
                }
                g.x = self.rx + reach * si + ex;
                g.z = self.rz + reach * cc + ez;
                // Convert target point into local space so both hands meet cleanly at cursor/toy center!
                let gx_loc = (g.x - ox) * c - (g.z - oz) * s;
                let gz_loc = (g.x - ox) * s + (g.z - oz) * c;
                if g.h > 4.0 {
                    // Toy ball drag: invert `RootFrame` pitch so BOTH hands rest directly ON TOP of the ball crown
                    // while clamping reach to match `DragPush`'s compact chibi arm proportions!
                    let (sp, cp) = p.root.pitch.sin_cos();
                    let pv = p.root.pivot_y;
                    let paddle = if self.gait == Gait::Idle {
                        0.0
                    } else {
                        (g.t * TAU / 0.56).sin() * 1.2
                    };
                    let spread = 8.2;
                    let gx_c = gx_loc.clamp(-6.5, 6.5);
                    let z_top = (gz_loc - 2.0).clamp(18.0, 31.5);
                    let crown_y = g.h + 1.8;

                    let dy_l = (crown_y + paddle) - p.root.y - pv;
                    let dz_l = z_top + paddle * 1.0;
                    let ly_loc = dy_l * cp + dz_l * sp + pv;
                    let lz_loc = -dy_l * sp + dz_l * cp;

                    let dy_r = (crown_y - paddle) - p.root.y - pv;
                    let dz_r = z_top - paddle * 1.0;
                    let ry_loc = dy_r * cp + dz_r * sp + pv;
                    let rz_loc = -dy_r * sp + dz_r * cp;

                    p.arm_l.x = mix(p.arm_l.x, gx_c + spread, w * 0.96);
                    p.arm_l.y = mix(p.arm_l.y, ly_loc, w * 0.96);
                    p.arm_l.z = mix(p.arm_l.z, lz_loc, w * 0.96);
                    p.arm_r.x = mix(p.arm_r.x, gx_c - spread, w * 0.96);
                    p.arm_r.y = mix(p.arm_r.y, ry_loc, w * 0.96);
                    p.arm_r.z = mix(p.arm_r.z, rz_loc, w * 0.96);
                } else {
                    // Desktop DragPush: preserve authored chibi arm proportions (~z=27.5) with gentle
                    // cursor steering instead of stretching arms out to quadruped D_REACH (41.8..56.0)!
                    let steer_x = gx_loc.clamp(-6.0, 6.0) * 0.45;
                    let dz_nudge = ((gz_loc - D_REACH) * 0.18).clamp(-4.0, 1.0);
                    p.arm_l.x = mix(p.arm_l.x, p.arm_l.x + steer_x, w);
                    p.arm_r.x = mix(p.arm_r.x, p.arm_r.x + steer_x, w);
                    p.arm_l.z = mix(p.arm_l.z, (p.arm_l.z + dz_nudge).clamp(16.0, 27.5), w);
                    p.arm_r.z = mix(p.arm_r.z, (p.arm_r.z + dz_nudge).clamp(16.0, 27.5), w);
                }
                p.chest.x += (ex * cc - ez * si) * 0.15 * w;
                p.chest.z += (ex * si + ez * cc) * 0.15 * w;
                return;
            }
        }

        if let Some(pw) = self.punch {
            let w = ss(0.12, HIT_TIME, pw.t) * (1.0 - ss(0.56, 0.86, pw.t));
            if w <= 1e-4 {
                return;
            }
            let hx = if pw.hit {
                pw.hx.unwrap_or(self.hp_x)
            } else {
                self.hp_x
            };
            let hz = if pw.hit {
                pw.hz.unwrap_or(self.hp_z)
            } else {
                self.hp_z
            };
            let hit_l = matches!(pw.side, ActionSide::Left | ActionSide::Both);
            let hit_r = matches!(pw.side, ActionSide::Right | ActionSide::Both);
            let n_hits = if pw.side == ActionSide::Both { 2.0 } else { 1.0 };
            let part = 0.25 / n_hits;
            let clip = pw.side.punch_clip();
            let hit_pose = self.clips.pose(clip, HIT_TIME, 0.0);

            // Convert exact clicked world point `(hx, hz)` into buddy-local coordinates!
            let tgt_lx = (hx - ox) * c - (hz - oz) * s;
            let tgt_lz = (hx - ox) * s + (hz - oz) * c;

            if hit_l {
                let want_x = if pw.side == ActionSide::Both {
                    tgt_lx + 7.0
                } else {
                    tgt_lx
                };
                let mut ex = want_x - hit_pose.arm_l.x;
                let mut ez = tgt_lz - hit_pose.arm_l.z;
                let el = ex.hypot(ez);
                if el > 34.0 {
                    ex *= 34.0 / el;
                    ez *= 34.0 / el;
                }
                p.arm_l.x += ex * w;
                p.arm_l.z += ez * w;
                p.chest.x += ex * w * part;
                p.chest.z += ez * w * part;
            }
            if hit_r {
                let want_x = if pw.side == ActionSide::Both {
                    tgt_lx - 7.0
                } else {
                    tgt_lx
                };
                let mut ex = want_x - hit_pose.arm_r.x;
                let mut ez = tgt_lz - hit_pose.arm_r.z;
                let el = ex.hypot(ez);
                if el > 34.0 {
                    ex *= 34.0 / el;
                    ez *= 34.0 / el;
                }
                p.arm_r.x += ex * w;
                p.arm_r.z += ez * w;
                p.chest.x += ex * w * part;
                p.chest.z += ez * w * part;
            }
        }
    }

    pub fn step(&mut self, dt_raw: f64, now_ms: f64) -> BuddyFrame {
        let dt = dt_raw.clamp(0.001, 0.05);
        self.clock_ms = now_ms;
        self.events.clear();
        self.events.append(&mut self.pending_events);

        if let Some(g) = self.grip {
            self.still_time = 0.0;
            if now_ms > g.until {
                self.drop_grip();
            }
        }

        // 0. Exact CatCursor quiet-window re-arm & queued Shake gesture dispatch!
        if self.shake_info.n > 0 && now_ms - self.last_shake_t > QUIET * 1000.0 {
            self.shake_info = ShakeRead::default();
        }
        if now_ms - self.last_shake_t > QUIET * 1000.0
            && now_ms > self.cool_until
            && !self.sleeping
            && self.active.is_none()
        {
            self.armed = true;
            self.block_soft = false;
        }
        if let Some(n) = self.fired.take() {
            let spinfall_now = self
                .active
                .map(|a| a.clip == ClipId::SpinFall && !a.demo)
                .unwrap_or(false);
            if !self.wheel.drag && !(Self::is_shake_gently(n) && spinfall_now) {
                self.sleeping = false;
                self.loading_pose_active = false;
                self.stroll = None;
                self.idle_walk = None;
                self.lying_fd_anchor = None;
                self.dash = None;
                self.toy_kick_active = false;
                self.toy_kick_phase = 0.0;
                self.toy_kick_hit_done = false;
                self.punch = None;
                self.punch_q.clear();
                self.waiting = None;
                self.grip = None;
                self.roll_active = false;
                self.wheel.pending = false;
                self.wheel.target_yaw = None;
                self.idle_mode = ClipId::Idle;
                let hx = if self.hold > 0.0 || !self.shake_detect_enabled {
                    self.hold_x
                } else {
                    self.fx(self.ptr_x)
                };
                let hz = if self.hold > 0.0 || !self.shake_detect_enabled {
                    self.hold_z
                } else {
                    self.fz(self.ptr_y)
                };
                let sh_len = self.fx(if self.shake_info.len > 0.0 {
                    self.shake_info.len
                } else {
                    40.0
                });
                let blend_in = if Self::is_shake_gently(n) { 0.22 } else { 0.12 };
                self.last_started_shake = Some(n);
                self.start_one_shot(n, None, false, blend_in);
                if let Some(act) = self.active.as_mut() {
                    act.hx = Some(hx);
                    act.hz = Some(hz);
                    act.sh_len = sh_len;
                    act.far = 0.0;
                    if n == ClipId::BellyFlutter {
                        // Turn cleanly toward the user (`yaw = 0.0`) before/while lying horizontally!
                        act.turn_to = Some(0.0);
                    }
                }
                if Self::is_shake_gently(n) {
                    // Keep `armed = true` so user can escalate Shake Gently -> Shake Hard (`SpinFall`)
                    self.armed = true;
                } else {
                    self.block_soft = true;
                }
            }
        }

        let toy_grip_active = self.grip.map(|g| g.on && g.h > 4.0).unwrap_or(false);
        let (mut t_pt_x, mut t_pt_z) = if toy_grip_active {
            if let Some((tx, ty_g)) = self.toy_push_target {
                (self.fx(tx), self.fz(ty_g))
            } else {
                (self.fx(self.ptr_x), self.fz(self.ptr_y))
            }
        } else {
            (self.fx(self.ptr_x), self.fz(self.ptr_y))
        };
        let pv = self.pointer_vel();
        let mut vp = (pv.0 / self.scale, pv.1 / (self.scale * self.se));

        // Exact CatCursor `hold` stabilization while stroking + anchor pinning during Shake Gently!
        let shaking = self.shake_info.hold
            && !self.is_dragging()
            && !self.wheel.drag
            && self.active.is_none()
            && !self.sleeping;
        if shaking {
            let hx = self.fx(self.shake_info.x);
            let hz = self.fz(self.shake_info.y);
            if self.hold < 0.02 {
                self.hold_x = hx;
                self.hold_z = hz;
            }
            self.hold_x += (hx - self.hold_x) * (1.0 - (-dt / 0.1).exp());
            self.hold_z += (hz - self.hold_z) * (1.0 - (-dt / 0.1).exp());
            if (t_pt_x - self.hold_x).hypot(t_pt_z - self.hold_z)
                > self.fx(self.shake_info.len) * 1.05 + 28.0
            {
                self.shake_info = ShakeRead::default();
            }
        }
        self.hold += ((if shaking { 1.0 } else { 0.0 }) - self.hold) * (1.0 - (-dt / 0.05).exp());
        if self.hold < 0.003 {
            self.hold = 0.0;
        }
        if self.hold > 0.0 {
            t_pt_x = mix(t_pt_x, self.hold_x, self.hold);
            t_pt_z = mix(t_pt_z, self.hold_z, self.hold);
            vp.0 *= 1.0 - self.hold;
            vp.1 *= 1.0 - self.hold;
        }
        if let Some(act) = self.active {
            if Self::is_shake_gently(act.clip) {
                t_pt_x = act.hx.unwrap_or(t_pt_x);
                t_pt_z = act.hz.unwrap_or(t_pt_z);
                vp = (0.0, 0.0);
            }
        }

        // 1. Exact CatCursor scrolling & middle-drag Roll state machine
        self.wheel.settle_t = (self.wheel.settle_t - dt).max(0.0);
        let target_wheel_rate = if self.wheel.drag {
            self.wheel.drag_dist / dt
        } else if now_ms < self.wheel.demo {
            1800.0
        } else {
            self.wheel.d.abs() / dt
        };
        let rate_tau = if self.wheel.drag { 0.09 } else { 0.14 };
        if self.wheel.pending && target_wheel_rate <= 0.0 {
            // Preserve initial flick impulse while turning toward target yaw before Roll starts
            self.wheel.rate = self.wheel.rate.max(ROLL_PX_MIN);
        } else {
            self.wheel.rate +=
                (target_wheel_rate - self.wheel.rate) * (1.0 - (-dt / rate_tau).exp());
        }
        self.wheel.d = 0.0;
        self.wheel.drag_dist = 0.0;
        let rolling = self.wheel.drag || now_ms < self.wheel.until;

        let spinfall_active = self
            .active
            .map(|a| a.clip == ClipId::SpinFall)
            .unwrap_or(false);
        if (rolling || self.wheel.pending)
            && !self.roll_active
            && !spinfall_active
            && self.punch.is_none()
            && self.waiting.is_none()
            && self.grip.is_none()
        {
            let was_special = self.sleeping
                || self.loading_pose_active
                || self.toy_kick_active
                || self.idle_mode != ClipId::Idle
                || self.active.is_some();
            self.stroll = None;
            self.idle_walk = None;
            self.sleeping = false;
            self.loading_pose_active = false;
            self.toy_kick_active = false;
            self.idle_mode = ClipId::Idle;
            self.active = None;
            self.still_time = 0.0;
            if was_special {
                self.start_blend(0.14);
            }

            // Vertical wheel -> face user (`yaw = 0.0`) first; Horizontal wheel -> face right (`yaw = +PI/2`) first!
            let need_turn = if !self.wheel.drag {
                if let Some(tyaw) = self.wheel.target_yaw {
                    wrap(tyaw - self.yaw).abs() > 0.10
                } else {
                    false
                }
            } else {
                false
            };

            if need_turn {
                self.wheel.pending = true;
                self.wheel.until = self.wheel.until.max(now_ms + ROLL_QUIET * 1000.0);
            } else {
                self.wheel.pending = false;
                self.roll_active = true;
                self.roll_phase = 0.0;
                self.roll_sum = 0.0;
                self.roll_v = 0.0;
                self.start_blend(0.14);
            }
        }

        if self.roll_active {
            self.still_time = 0.0;
            let v = if self.wheel.drag {
                if self.wheel.rate < 8.0 {
                    0.0
                } else {
                    (self.wheel.rate / (165.0 * self.scale)).clamp(0.45, ROLL_RATE_MAX)
                }
            } else if rolling {
                self.wheel.dir
                    * mix(
                        ROLL_RATE_MIN,
                        ROLL_RATE_MAX,
                        ss(ROLL_PX_MIN, ROLL_PX_MAX, self.wheel.rate),
                    )
            } else {
                let s = if self.roll_v == 0.0 {
                    if self.wheel.dir == 0.0 {
                        1.0
                    } else {
                        self.wheel.dir
                    }
                } else {
                    self.roll_v.signum()
                };
                s * self.roll_v.abs().max(ROLL_FINISH)
            };
            // Exact CatCursor roll integration: `v` is directly in revolutions/sec (`0.45..3.0 rev/s`),
            // landing smoothly at `ROLL_UP = 0.9` upon release without dividing by `dur`!
            self.roll_v += (v - self.roll_v) * (1.0 - (-dt / 0.07).exp());
            let p0 = self.roll_phase - ROLL_UP;
            self.roll_phase += self.roll_v * dt;
            self.roll_sum += self.roll_v.abs() * dt;
            let p1 = self.roll_phase - ROLL_UP;
            let landed = (p0.floor() as i64) != (p1.floor() as i64);
            if !rolling && landed && self.roll_sum > 0.6 {
                self.roll_active = false;
                self.roll_phase = ROLL_UP;
                self.roll_v = 0.0;
                self.roll_sum = 0.0;
                self.wheel.pending = false;
                self.wheel.target_yaw = None;
                self.wheel.anchor_ptr = None;
                if !self.wheel.drag {
                    self.wheel.settle_t = 0.35;
                    let dx = self.fx(self.ptr_x) - self.rx;
                    let dz = self.fz(self.ptr_y) - self.rz;
                    if dx.hypot(dz) > 6.0 {
                        self.want = dx.atan2(dz);
                    }
                }
                self.anchor_x = self.ptr_x;
                self.anchor_y = self.ptr_y;
                self.start_blend(0.26);
            }
        }

        // 2. Track stillness, rouse Idle/ToyKick/Stretch/Scratch on OS Loading (NEVER waking Sleep!),
        //    and trigger exact CatCursor pre-Idle/pre-Loading `Stroll` (circular sidestep orbit at D_REACH!)
        let is_load = self.loading || now_ms < self.load_until;
        if is_load
            && self.punch.is_none()
            && !self.sleeping
            && !self.roll_active
            && self.grip.is_none()
        {
            let idle_act_non_demo = self
                .active
                .map(|a| Self::is_idle_action(a.clip) && !a.demo)
                .unwrap_or(false);
            if self.idle_walk.is_some() {
                self.idle_walk = None;
            }
            if idle_act_non_demo {
                self.active = None;
                self.gait = Gait::Idle;
                self.idle_mode = ClipId::Idle;
                self.still_time = self.still_time.max(0.25);
                self.start_blend(0.20);
            } else if self.toy_kick_active {
                self.toy_kick_active = false;
                self.toy_kick_phase = 0.0;
                self.toy_kick_hit_done = false;
                self.gait = Gait::Idle;
                self.idle_mode = ClipId::Idle;
                self.still_time = self.still_time.max(0.25);
                self.start_blend(0.20);
            } else if self.idle_mode != ClipId::Idle {
                self.idle_mode = ClipId::Idle;
                self.gait = Gait::Idle;
                self.idle_phase = 0.0;
                self.still_time = self.still_time.max(0.25);
                self.start_blend(0.20);
            }
        }

        let playing_idle_action = self
            .active
            .map(|a| Self::is_idle_action(a.clip) && !a.demo)
            .unwrap_or(false);
        let frozen_by_active = self.active.is_some() || self.sleeping || self.toy_kick_active;
        if (!frozen_by_active || playing_idle_action)
            && self.punch.is_none()
            && self.waiting.is_none()
            && !self.roll_active
            && self.grip.is_none()
        {
            self.still_time += dt;
            if playing_idle_action {
                self.idle_rest_timer += dt;
            }
        } else if self.toy_kick_active {
            // Keep stillness capped during active ToyKick instead of resetting to 0!
            self.still_time = self.still_time.min(self.rules.idle_sit_after);
        } else {
            self.still_time = 0.0;
        }
        if self.dash.is_some() || self.punch.is_some() {
            self.still_time = self.still_time.min(0.05);
        }

        let resting = !frozen_by_active
            && self.punch.is_none()
            && self.waiting.is_none()
            && self.idle_mode == ClipId::Idle
            && self.idle_walk.is_none()
            && !self.roll_active
            && !self.loading_pose_active
            && self.grip.is_none()
            && self.dash.is_none()
            && self.hold == 0.0
            && self.gait == Gait::Idle
            && (self.nearby_toy.is_none() || is_load);

        if resting
            && self.formation_drive.is_none()
            && self.stroll.is_none()
            && self.wheel.settle_t <= 0.0
            && self.still_time > if is_load { 0.2 } else { FACE_AFTER }
        {
            let y = self.rest_yaw();
            let tx = self.fx(self.ptr_x) - D_REACH * y.sin();
            let tz = self.fz(self.ptr_y) - D_REACH * y.cos();
            let spot_err = (tx - self.rx).hypot(tz - self.rz);
            if wrap(y - self.yaw).abs() > 0.25 || spot_err > 10.0 {
                self.stroll = Some(Stroll {
                    to: y,
                    w: 95.0 / D_REACH,
                });
            }
        }
        if let Some(st) = self.stroll {
            let tx = self.fx(self.ptr_x) - D_REACH * st.to.sin();
            let tz = self.fz(self.ptr_y) - D_REACH * st.to.cos();
            let spot_err = (tx - self.rx).hypot(tz - self.rz);
            if (wrap(st.to - self.yaw).abs() < 0.03 && spot_err < 5.0)
                || self.punch.is_some()
                || (!resting && !self.roll_active)
            {
                self.stroll = None;
            }
        }

        // If a formation spot moves away while this character is seated/lying/sleeping, smoothly stand up
        // and walk to the new spot instead of staying frozen or teleporting!
        // Exception: Multi-char Leader intentionally walks off its triangle vertex for `LieSide` / `Sleep`
        // / `IdleProneKick`, so only wake Leader if `fd` itself moved (mouse moved / new triangle)!
        if let Some(fd) = self.formation_drive {
            if self.toy_kick_active {
                // Never let formation drive interrupt or reset an active in-place ToyKick!
            } else {
                let leader_off_spot_idle = self.is_leader
                    && (self.idle_walk.is_some()
                        || Self::is_lying_idle(self.idle_mode)
                        || self.sleeping);
                let fd_moved = self
                    .lying_fd_anchor
                    .map(|(ax, ay)| (fd.x_px - ax).hypot(fd.y_px - ay) > 6.0)
                    .unwrap_or(true);
                if !(leader_off_spot_idle && !fd_moved) {
                    self.lying_fd_anchor = None;
                    let gd = (self.fx(fd.x_px) - self.rx).hypot(self.fz(fd.y_px) - self.rz);
                    if gd > 6.0 && self.active.is_none() {
                        if self.idle_mode != ClipId::Idle {
                            self.idle_mode = ClipId::Idle;
                            self.idle_phase = 0.0;
                            self.idle_since_move = 0.0;
                            self.start_blend(0.24);
                        }
                        if self.sleeping {
                            self.sleeping = false;
                            self.idle_since_move = 0.0;
                            self.start_blend(0.28);
                        }
                    }
                    if gd > 5.0 {
                        self.still_time = 0.0;
                        self.idle_since_move = 0.0;
                    }
                }
            }
        }

        // 3. Substepped exact CatCursor `move_root` OR 방안 2 `idle_walk` (real bipedal walk to lie/rest spot!)
        let can_move = !frozen_by_active && self.idle_mode == ClipId::Idle && !self.loading_pose_active;
        let mut arrived_idle_clip: Option<ClipId> = None;
        if can_move {
            if let Some(mut iw) = self.idle_walk {
                self.idle_since_move += dt;
                self.idle_rest_timer += dt;
                if iw.stand_wait > 0.0 {
                    iw.stand_wait = (iw.stand_wait - dt).max(0.0);
                    self.vx = 0.0;
                    self.vz = 0.0;
                    self.yaw_v *= (-dt / 0.05).exp();
                    self.idle_walk = Some(iw);
                } else if !iw.turning {
                    let dx = iw.x - self.rx;
                    let dz = iw.z - self.rz;
                    let d = dx.hypot(dz);
                    if d <= 3.0 {
                        self.rx = iw.x;
                        self.rz = iw.z;
                        self.vx = 0.0;
                        self.vz = 0.0;
                        iw.turning = true;
                        self.idle_walk = Some(iw);
                    } else {
                        self.want = dx.atan2(dz);
                        self.step_yaw_spring(dt, TURN_WN * 0.72, TURN_MAX * 0.72);

                        let align = ss(-0.15, 0.65, wrap(self.want - self.yaw).cos());
                        let base_spd = mix(34.0, 86.0, ss(3.0, 16.0, d)) * align;
                        let step_d = (base_spd * dt).min(d);
                        let ux = dx / d;
                        let uz = dz / d;
                        self.rx += ux * step_d;
                        self.rz += uz * step_d;
                        self.vx = ux * step_d / dt;
                        self.vz = uz * step_d / dt;
                        self.idle_walk = Some(iw);
                    }
                } else {
                    // Final in-place bipedal foot-stepped pivot to exact target yaw before lying/sitting!
                    self.vx = 0.0;
                    self.vz = 0.0;
                    self.want = iw.yaw;
                    self.step_yaw_spring(dt, TURN_WN * 0.68, TURN_MAX * 0.65);
                    if wrap(iw.yaw - self.yaw).abs() < 0.06 && self.yaw_v.abs() < 0.65 {
                        self.yaw = iw.yaw;
                        self.yaw_v = 0.0;
                        self.idle_walk = None;
                        arrived_idle_clip = Some(iw.next_clip);
                    } else {
                        self.idle_walk = Some(iw);
                    }
                }
            } else {
                let n_sub = ((dt / 0.006).ceil() as usize).max(1);
                let h = dt / n_sub as f64;
                let hp0 = (self.hp_x, self.hp_z);
                let mut avx = 0.0;
                let mut avz = 0.0;
                for i in 1..=n_sub {
                    let u = i as f64 / n_sub as f64;
                    self.move_root(h, (mix(hp0.0, t_pt_x, u), mix(hp0.1, t_pt_z, u)), vp);
                    avx += self.vx / n_sub as f64;
                    avz += self.vz / n_sub as f64;
                }
                self.vx = avx;
                self.vz = avz;
            }
        } else {
            self.vx = 0.0;
            self.vz = 0.0;
            if self.toy_kick_active {
                if let Some(nt) = self.nearby_toy {
                    let dx = nt.x - self.rx;
                    let dz = nt.z - self.rz;
                    if dx.hypot(dz) > 4.0 {
                        self.want = dx.atan2(dz);
                    }
                    self.step_yaw_spring(dt, TURN_WN * 0.75, TURN_MAX * 0.75);
                } else {
                    self.yaw_v *= (-dt / 0.06).exp();
                }
            } else if let Some(act) = self.active {
                let u = (act.t / act.dur.max(0.1)).clamp(0.0, 1.0);
                if matches!(
                    act.clip,
                    ClipId::BellyFlutter | ClipId::LieSide | ClipId::SnowAngel
                ) && u < 0.17
                {
                    if let Some(ty) = act.turn_to {
                        let rem = (0.17 - u).max(0.015) * act.dur;
                        let step = wrap(ty - self.yaw) * (dt / rem).min(1.0);
                        self.yaw = wrap(self.yaw + step);
                        self.want = self.yaw;
                    }
                } else {
                    self.yaw_v *= (-dt / 0.05).exp();
                }
            } else if matches!(self.idle_mode, ClipId::LieSide | ClipId::SnowAngel) {
                // Smoothly turn slightly upward-oblique (`yaw -> -0.46 rad`) when entering `LieSide` / `SnowAngel`
                // so the character lies diagonally above/away from the mouse cursor!
                let err = wrap(-0.46 - self.yaw);
                if err.abs() > 0.01 {
                    let step = err * (1.0 - (-dt / 0.14).exp());
                    self.yaw = wrap(self.yaw + step);
                    self.want = self.yaw;
                }
                self.yaw_v *= (-dt / 0.06).exp();
            } else {
                self.yaw_v *= (-dt / 0.05).exp();
            }
        }
        self.hp_x = t_pt_x;
        self.hp_z = t_pt_z;

        let (syw, cy) = self.yaw.sin_cos();
        let deep = syw.hypot(cy * 0.72);
        let fwd = self.vx * syw + self.vz * cy;
        self.speed += (fwd.hypot(0.45 * (self.vx * cy - self.vz * syw)) - self.speed)
            * (1.0 - (-dt / 0.045).exp());
        let pace = self.speed * deep;

        // Exact CatCursor `waiting` Dash-click dispatch right before arrival (`eta < 0.07s`)!
        if self.waiting.is_some() {
            let ex = (t_pt_x - self.rx).hypot(t_pt_z - self.rz) - D_REACH;
            let eta = self.dash.map(|d| ex / d.v.max(1.0)).unwrap_or(0.0);
            if self.dash.is_none() || eta < 0.07 {
                if let Some(q) = self.waiting.take() {
                    for s in q {
                        self.enqueue_punch(s);
                    }
                }
            }
        }

        if let Some(next_clip) = arrived_idle_clip {
            self.gait = Gait::Idle;
            self.speed = 0.0;
            self.enter_idle_clip_in_place(next_clip);
        }

        // 4. Exact CatCursor Gait hysteresis + `match_phase` stride alignment (caps Run/Fly -> Walk while gripping!)
        //    Skip gait blend overrides while `Roll` / stationary clips own the base pose (matching CatCursor!)
        let prev_gait = self.gait;
        if frozen_by_active || self.roll_active || self.idle_mode != ClipId::Idle || self.loading_pose_active {
            self.gait = Gait::Idle;
            self.slow_t = 0.0;
            self.fast_t = 0.0;
        } else if let Some(iw) = self.idle_walk {
            // During 방안 2 Walk-to-LieSpot: brisk `Gait::Walk` with hysteresis (no Walk<->Idle flicker!)
            let walk_thr = if prev_gait == Gait::Walk {
                WALK_OFF
            } else {
                WALK_ON * 0.55
            };
            let walking_now = iw.stand_wait <= 0.0 && !iw.turning && self.speed > walk_thr;
            self.gait = if walking_now { Gait::Walk } else { Gait::Idle };
            self.slow_t = 0.0;
            self.fast_t = 0.0;
            if self.gait != prev_gait {
                if self.gait == Gait::Idle {
                    self.start_blend(0.16);
                } else {
                    self.gait_phase = self.match_phase(Gait::Walk);
                    self.start_blend(0.13);
                }
            }
        } else {
            let fast_gait = if self.wings_enabled {
                Gait::Fly
            } else {
                Gait::Run
            };
            let walk_only_form = self.formation_drive.map(|d| d.walk_only).unwrap_or(false);
            if (self.grip.is_some() || walk_only_form || self.stroll.is_some())
                && matches!(self.gait, Gait::Run | Gait::Fly)
            {
                self.gait = Gait::Walk;
            }
            self.slow_t = if pace < WALK_OFF { self.slow_t + dt } else { 0.0 };
            if matches!(self.gait, Gait::Run | Gait::Fly) {
                if pace < RUN_OFF {
                    self.gait = if pace < WALK_ON {
                        Gait::Idle
                    } else {
                        Gait::Walk
                    };
                } else {
                    self.gait = fast_gait;
                }
            } else if pace > RUN_ON
                && self.grip.is_none()
                && !walk_only_form
                && self.stroll.is_none()
            {
                self.fast_t += dt;
                if self.fast_t > 0.07 * (1.0 - ss(190.0, 290.0, pace)) {
                    self.gait = fast_gait;
                }
            } else if self.gait == Gait::Walk {
                if self.slow_t > 0.05 {
                    self.gait = Gait::Idle;
                }
            } else if pace > WALK_ON && self.stroll.is_none() {
                self.gait = Gait::Walk;
            }
            if pace <= RUN_ON {
                self.fast_t = 0.0;
            }
            if self.gait != prev_gait {
                if self.gait == Gait::Idle {
                    self.start_blend(0.17);
                } else {
                    self.gait_phase = self.match_phase(self.gait);
                    self.start_blend(if prev_gait == Gait::Idle { 0.13 } else { 0.11 });
                }
            }
        }

        // Advance gait cycle scaled by rig-unit ground speed
        match self.gait {
            Gait::Walk => {
                let cyc = (self.speed / WALK_STRIDE).clamp(1.1, 4.4);
                self.gait_phase = (self.gait_phase + cyc * dt).rem_euclid(1.0);
            }
            Gait::Run => {
                let cyc = (self.speed / RUN_STRIDE).clamp(1.8, 7.2);
                self.gait_phase = (self.gait_phase + cyc * dt).rem_euclid(1.0);
            }
            Gait::Fly => {
                let cyc = (self.speed / FLY_STRIDE).clamp(2.2, 6.8);
                self.gait_phase = (self.gait_phase + cyc * dt).rem_euclid(1.0);
            }
            Gait::Idle => {}
        }

        // 5. Seated Loading entry/exit (exact CatCursor!), Nearby Toy Kick, 6-Pose Idle Variety, Stretch/Scratch, Rest!
        if self.loading_pose_active {
            if !is_load {
                self.loading_pose_active = false;
                self.still_time = self.still_time.max(self.rules.idle_sit_after);
                let next = self.pick_idle_variety_clip();
                self.begin_idle_transition(next);
            } else {
                let dur = self.clips.clip_duration(ClipId::Loading).max(0.4);
                self.load_phase = (self.load_phase + dt / dur).rem_euclid(1.0);
            }
            self.toy_kick_active = false;
        } else if self.active.is_none()
            && self.punch.is_none()
            && self.waiting.is_none()
            && !self.sleeping
            && !self.roll_active
            && self.grip.is_none()
            && self.dash.is_none()
            && self.gait == Gait::Idle
        {
            if is_load {
                self.toy_kick_active = false;
                if self.stroll.is_none() && self.hold == 0.0 && self.idle_mode == ClipId::Idle && self.still_time > 0.22 {
                    self.loading_pose_active = true;
                    self.load_phase = 0.0;
                    self.start_blend(0.30);
                }
            } else if self.toy_kick_active {
                let dur = self.clips.clip_duration(ClipId::ToyKick).max(0.4);
                let prev_u = self.toy_kick_phase;
                self.toy_kick_phase += dt / dur;
                if !self.toy_kick_hit_done
                    && prev_u < TOY_KICK_HIT
                    && self.toy_kick_phase >= TOY_KICK_HIT
                {
                    self.toy_kick_hit_done = true;
                    if let Some(nt) = self.nearby_toy {
                        let dx = nt.x - self.rx;
                        let dz = nt.z - self.rz;
                        let dl = dx.hypot(dz).max(1e-6);
                        self.events.push(BuddyEvent::ToyKick {
                            toy_idx: nt.idx,
                            dir_x: dx / dl,
                            dir_z: dz / dl,
                        });
                    }
                }
                if self.nearby_toy.is_none() {
                    // Finish kick follow-through after impact before returning cleanly to Idle!
                    if !self.toy_kick_hit_done || self.toy_kick_phase >= 0.72 {
                        self.toy_kick_active = false;
                        self.toy_kick_phase = 0.0;
                        self.toy_kick_hit_done = false;
                        self.idle_mode = ClipId::Idle;
                        self.idle_phase = 0.0;
                        self.still_time = 0.0;
                        self.start_blend(0.30);
                    }
                } else if self.toy_kick_phase >= 1.0 {
                    self.toy_kick_phase -= 1.0;
                    self.toy_kick_hit_done = false;
                }
            } else if self.nearby_toy.is_some()
                && self.still_time >= 0.45
                && self.idle_walk.is_none()
                && !Self::is_lying_idle(self.idle_mode)
            {
                self.stroll = None;
                self.idle_walk = None;
                self.toy_kick_active = true;
                self.toy_kick_phase = 0.0;
                self.toy_kick_hit_done = false;
                self.idle_mode = ClipId::Idle;
                self.start_blend(0.28);
            } else if self.stroll.is_none() && self.idle_walk.is_none() {
                self.idle_since_move += dt;
                self.idle_rest_timer += dt;

                // Check post-5-minute Rest branch FIRST so simultaneous expiry with `idle_switch_timer`
                // never lets Stretch/Scratch and Sleep clobber each other on the same tick!
                if self.idle_rest_timer >= self.rules.rest_after {
                    self.idle_rest_timer = 0.0;
                    let rest_p = self.rules.current_rest_chance();
                    if self.rand01() < rest_p {
                        self.begin_idle_transition(ClipId::Sleep);
                    } else {
                        let next = self.pick_idle_variety_clip();
                        self.begin_idle_transition(next);
                    }
                } else if self.still_time >= self.rules.idle_sit_after {
                    if self.idle_mode == ClipId::Idle {
                        let next = self.pick_idle_variety_clip();
                        self.begin_idle_transition(next);
                    } else {
                        self.idle_switch_timer -= dt;
                        if self.idle_switch_timer <= 0.0 {
                            self.schedule_next_idle_switch();
                            let roll = self.rand01();
                            if roll < self.rules.stretch_chance {
                                self.begin_idle_transition(ClipId::IdleStretch);
                            } else if roll < self.rules.stretch_chance + self.rules.scratch_chance {
                                self.begin_idle_transition(ClipId::IdleScratch);
                            } else {
                                let next = self.pick_idle_variety_clip();
                                self.begin_idle_transition(next);
                            }
                        }
                    }
                }
            }
        } else {
            self.toy_kick_active = false;
        }

        // 6. Advance Active One-Shot Clip (Shake Gently, SpinFall, Stretch, Scratch, Demo)
        let mut finished_clip: Option<(ClipId, bool, bool)> = None;
        if let Some(mut act) = self.active {
            let prev_u = (act.t / act.dur.max(0.1)).clamp(0.0, 1.0);
            act.t += dt;
            let u = (act.t / act.dur.max(0.1)).clamp(0.0, 1.0);

            // Emit stretch-punch hit event at HIT_TIME (for any demo one-shot)!
            if let Some(side) = act.action_side {
                if !act.hit_emitted && u >= HIT_TIME {
                    act.hit_emitted = true;
                    let hx = self.sx(self.rx + self.yaw.sin() * D_REACH);
                    let hy = self.sy(self.rz + self.yaw.cos() * D_REACH);
                    self.events.push(BuddyEvent::Hit { side, x: hx, y: hy });
                }
            }

            // Emit yawn audio trigger right as arms stretch up & mouth opens wide (`u = 0.16`, ~0.74s of 4.60s)!
            if act.clip == ClipId::IdleStretch && !act.yawn_emitted && prev_u < 0.16 && u >= 0.16 {
                act.yawn_emitted = true;
                self.events.push(BuddyEvent::StretchYawn);
            }

            // Emit squeaky window-wipe audio at exact 0.75s of IdleScratch (plays 2.25s -> ends at 3.00s)!
            if act.clip == ClipId::IdleScratch && !act.scratch_emitted && act.t >= 0.75 {
                act.scratch_emitted = true;
                self.events.push(BuddyEvent::ScratchSqueak);
            }

            // Exact CatCursor Shake Gently `far > 0.14` cursor-escape tracking!
            let mut gone = false;
            if Self::is_shake_gently(act.clip) {
                self.still_time = 0.0;
                self.anchor_x = self.ptr_x;
                self.anchor_y = self.ptr_y;
                if !act.demo {
                    let hx = act.hx.unwrap_or(self.hp_x);
                    let hz = act.hz.unwrap_or(self.hp_z);
                    let dist = (self.fx(self.ptr_x) - hx).hypot(self.fz(self.ptr_y) - hz);
                    act.far = if dist > (act.sh_len * 1.2).max(80.0) {
                        act.far + dt
                    } else {
                        0.0
                    };
                    gone = act.far > 0.14;
                }
            } else if act.clip == ClipId::SpinFall {
                self.still_time = 0.0;
                self.anchor_x = self.ptr_x;
                self.anchor_y = self.ptr_y;
            }

            if act.t >= act.dur || gone {
                finished_clip = Some((act.clip, act.demo, gone));
                self.active = None;
            } else {
                self.active = Some(act);
            }
        }

        if let Some((done_clip, was_demo, gone)) = finished_clip {
            if Self::is_shake_gently(done_clip) {
                self.gait = Gait::Idle;
                self.block_soft = false;
                self.armed = true;
                self.shake.reset();
                self.shake_info = ShakeRead::default();
                self.cool_soft = now_ms + if gone { 350.0 } else { 120.0 };
                self.start_blend(if gone { 0.20 } else { 0.24 });
            } else if done_clip == ClipId::SpinFall {
                self.gait = Gait::Idle;
                self.cool_until = now_ms + COOLDOWN * 1000.0;
                self.armed = false;
                if !was_demo
                    && (self.fx(self.ptr_x) - self.rx).hypot(self.fz(self.ptr_y) - self.rz)
                        > D_REACH + 30.0
                {
                    self.start_dash();
                }
                self.start_blend(0.18);
            } else if Self::is_idle_action(done_clip) && !was_demo {
                let next = self.pick_idle_variety_clip();
                self.begin_idle_transition(next);
            } else {
                self.start_blend(0.16);
            }
        }

        // 7. Evaluate Base Pose at `yaw_base = 0.0` (exact CatCursor: `self.yaw` is added AFTER BlendState!)
        let (base_state, mut pose) = if let Some(act) = self.active {
            let single_dur = self.clips.clip_duration(act.clip).max(0.1);
            let u = if act.looped {
                (act.t / single_dur).rem_euclid(1.0)
            } else {
                (act.t / act.dur.max(0.1)).clamp(0.0, 1.0)
            };
            (act.clip.name(), self.clips.pose(act.clip, u, 0.0))
        } else if self.sleeping {
            let dur = self.clips.clip_duration(ClipId::Sleep).max(0.4);
            self.sleep_phase = (self.sleep_phase + dt / dur).rem_euclid(1.0);
            ("sleep", self.clips.pose(ClipId::Sleep, self.sleep_phase, 0.0))
        } else if self.roll_active {
            (
                "roll",
                self.clips
                    .pose(ClipId::Roll, self.roll_phase.rem_euclid(1.0), 0.0),
            )
        } else if self.loading_pose_active {
            (
                "loading",
                self.clips.pose(ClipId::Loading, self.load_phase, 0.0),
            )
        } else if self.toy_kick_active {
            (
                "toyKick",
                self.clips.pose(ClipId::ToyKick, self.toy_kick_phase, 0.0),
            )
        } else {
            match self.gait {
                Gait::Walk => ("walk", self.clips.pose(ClipId::Walk, self.gait_phase, 0.0)),
                Gait::Run => ("run", self.clips.pose(ClipId::Run, self.gait_phase, 0.0)),
                Gait::Fly => ("fly", self.clips.pose(ClipId::Fly, self.gait_phase, 0.0)),
                Gait::Idle => {
                    let dur = self.clips.clip_duration(self.idle_mode).max(0.5);
                    self.idle_phase = (self.idle_phase + dt / dur).rem_euclid(1.0);
                    (
                        self.idle_mode.name(),
                        self.clips.pose(self.idle_mode, self.idle_phase, 0.0),
                    )
                }
            }
        };

        // 7b. Overlay Punch layer on top of Walk/Run/Fly/Idle (evaluated at `yaw_base = 0.0`, exact CatCursor!)
        let mut final_state = base_state;
        if self.punch.is_some() {
            let punch_state = self.apply_punch_layer(&mut pose, dt);
            if final_state == "idle" {
                if let Some(ps) = punch_state {
                    final_state = ps;
                }
            }
        }

        // 7c. Exact CatCursor `GripState` layered drag/toy-push overlay over live Walk/Idle!
        if let Some(mut g) = self.grip {
            let near = self.dash.is_none()
                && (t_pt_x - self.rx).hypot(t_pt_z - self.rz) < D_REACH + 34.0;
            g.t += dt;
            let can_grip = self.active.is_none() && !self.sleeping && !self.roll_active;
            let want_g = if g.on && near && can_grip { 1.0 } else { 0.0 };
            g.g += (want_g - g.g) * (1.0 - (-dt / 0.075).exp());
            if spinfall_active || (!g.on && g.g < 0.01) {
                self.grip = None;
            } else {
                let is_toy = g.h > 4.0;
                let g_clip = if is_toy {
                    ClipId::ToyPush
                } else {
                    ClipId::DragPush
                };
                let g_dur = self.clips.clip_duration(g_clip).max(0.3);
                if self.speed > 8.0 {
                    let cyc = (self.speed / WALK_STRIDE).clamp(1.0, 3.2);
                    g.phase = (g.phase + cyc * dt).rem_euclid(1.0);
                } else if !is_toy {
                    // Gently settle toward a neutral braced stance when holding still during desktop drag
                    let target = if g.phase > 0.25 && g.phase < 0.75 { 0.5 } else { 0.0 };
                    let diff = ((target - g.phase + 1.5).rem_euclid(1.0)) - 0.5;
                    g.phase = (g.phase + diff * (1.0 - (-dt / 0.14).exp())).rem_euclid(1.0);
                }
                let g_u = if is_toy {
                    if self.gait == Gait::Idle {
                        0.0
                    } else {
                        (g.t / g_dur).rem_euclid(1.0)
                    }
                } else {
                    g.phase
                };
                let s_pose = self.clips.pose(g_clip, g_u, 0.0);
                let gw = g.g;

                pose.root.pitch = mix(pose.root.pitch, s_pose.root.pitch, gw * 0.95);
                if !is_toy {
                    pose.root.y = mix(pose.root.y, s_pose.root.y, gw * 0.95);
                    pose.root.roll = mix(pose.root.roll, s_pose.root.roll, gw * 0.95);
                    pose.root.squash = mix(pose.root.squash, s_pose.root.squash, gw * 0.95);
                }
                pose.pelvis.x = mix(pose.pelvis.x, s_pose.pelvis.x, gw * 0.95);
                pose.pelvis.y = mix(pose.pelvis.y, s_pose.pelvis.y, gw * 0.95);
                pose.pelvis.z = mix(pose.pelvis.z, s_pose.pelvis.z, gw * 0.95);
                pose.pelvis.roll = mix(pose.pelvis.roll, s_pose.pelvis.roll, gw * 0.95);

                pose.chest.x = mix(pose.chest.x, s_pose.chest.x, gw * 0.95);
                pose.chest.y = mix(pose.chest.y, s_pose.chest.y, gw * 0.95);
                pose.chest.z = mix(pose.chest.z, s_pose.chest.z, gw * 0.95);
                pose.chest.roll = mix(pose.chest.roll, s_pose.chest.roll, gw * 0.95);

                pose.head.x = mix(pose.head.x, s_pose.head.x, gw * 0.90);
                pose.head.y = mix(pose.head.y, s_pose.head.y, gw * 0.90);
                pose.head.z = mix(pose.head.z, s_pose.head.z, gw * 0.90);
                pose.head.yaw = mix(pose.head.yaw, s_pose.head.yaw, gw * 0.90);
                pose.head.pitch = mix(pose.head.pitch, s_pose.head.pitch, gw * 0.90);
                pose.head.roll = mix(pose.head.roll, s_pose.head.roll, gw * 0.90);

                pose.ear_l.pitch = mix(pose.ear_l.pitch, s_pose.ear_l.pitch, gw);
                pose.ear_l.splay = mix(pose.ear_l.splay, s_pose.ear_l.splay, gw);
                pose.ear_r.pitch = mix(pose.ear_r.pitch, s_pose.ear_r.pitch, gw);
                pose.ear_r.splay = mix(pose.ear_r.splay, s_pose.ear_r.splay, gw);

                pose.tail.lift = mix(pose.tail.lift, s_pose.tail.lift, gw * 0.90);
                pose.tail.side = mix(pose.tail.side, s_pose.tail.side, gw * 0.90);
                pose.tail.curl_up = mix(pose.tail.curl_up, s_pose.tail.curl_up, gw * 0.90);
                pose.tail.curl_side = mix(pose.tail.curl_side, s_pose.tail.curl_side, gw * 0.90);
                pose.wings.flap = mix(pose.wings.flap, s_pose.wings.flap, gw * 0.85);

                // Both hands reach forward to grip/push!
                pose.arm_l.x = mix(pose.arm_l.x, s_pose.arm_l.x, gw);
                pose.arm_l.y = mix(pose.arm_l.y, s_pose.arm_l.y, gw);
                pose.arm_l.z = mix(pose.arm_l.z, s_pose.arm_l.z, gw);
                pose.arm_l.curl = mix(pose.arm_l.curl, s_pose.arm_l.curl, gw);
                pose.arm_r.x = mix(pose.arm_r.x, s_pose.arm_r.x, gw);
                pose.arm_r.y = mix(pose.arm_r.y, s_pose.arm_r.y, gw);
                pose.arm_r.z = mix(pose.arm_r.z, s_pose.arm_r.z, gw);
                pose.arm_r.curl = mix(pose.arm_r.curl, s_pose.arm_r.curl, gw);

                if is_toy {
                    // ToyPush: keep live Walk legs braced slightly behind the ball
                    pose.leg_l.z -= 5.0 * gw;
                    pose.leg_r.z -= 5.0 * gw;
                } else {
                    // Desktop DragPush: directly honor DragPush's authored braced trailing legs!
                    pose.leg_l.x = mix(pose.leg_l.x, s_pose.leg_l.x, gw);
                    pose.leg_l.y = mix(pose.leg_l.y, s_pose.leg_l.y, gw);
                    pose.leg_l.z = mix(pose.leg_l.z, s_pose.leg_l.z, gw);
                    pose.leg_l.curl = mix(pose.leg_l.curl, s_pose.leg_l.curl, gw);
                    pose.leg_r.x = mix(pose.leg_r.x, s_pose.leg_r.x, gw);
                    pose.leg_r.y = mix(pose.leg_r.y, s_pose.leg_r.y, gw);
                    pose.leg_r.z = mix(pose.leg_r.z, s_pose.leg_r.z, gw);
                    pose.leg_r.curl = mix(pose.leg_r.curl, s_pose.leg_r.curl, gw);
                }

                pose.eyes.squint = pose.eyes.squint.max(s_pose.eyes.squint * gw);
                pose.mouth.grin = pose.mouth.grin.max(s_pose.mouth.grin * gw);

                if gw > 0.25 {
                    final_state = if is_toy { "toyPush" } else { "dragPush" };
                }
                self.grip = Some(g);
            }
        }

        // 8. Apply vocal Meow/Woof overlay honoring embedded/custom `ClipId::Meow` keyframes
        // while keeping the happy smiling `:D` mouth synced to the authored lip-sync curve!
        if let Some((mut mt, loud)) = self.meow_t {
            let mdur = self.clips.clip_duration(ClipId::Meow).max(0.3);
            mt += dt;
            if mt >= mdur {
                self.meow_t = None;
            } else {
                self.meow_t = Some((mt, loud));
                let u = mt / mdur;
                let mp = self.clips.pose(ClipId::Meow, u, 0.0);
                let env = ss(0.0, MEOW_UP, u) * (1.0 - ss(MEOW_DOWN, 0.96, u));
                let grin_v = mp.mouth.grin.max(mp.mouth.open.clamp(0.0, 1.0));
                pose.mouth.grin = pose.mouth.grin.max(grin_v);
                pose.mouth.open = pose.mouth.open.max(mp.mouth.open * 0.25);
                pose.fx.meow = pose.fx.meow.max(if mp.fx.meow > 0.01 { mp.fx.meow } else { env });
                pose.fx.loud = loud;
                pose.head.pitch += if mp.head.pitch.abs() > 1e-4 {
                    mp.head.pitch * 0.45
                } else {
                    -env * 0.14
                };
            }
        }

        // 9. Exact CatCursor C1 velocity-continuous damped-offset quintic `BlendState`!
        //    - Tail channels (42..48) lag smoothly at `1.6 * dur`
        //    - FX channels (62..73) respond briskly at `0.45 * dur`
        pose.read_blend(&mut self.raw);
        if let Some(mut bl) = self.bl {
            if bl.fresh {
                bl.fresh = false;
                let prev_dt = self.last_dt.max(1e-4);
                for i in 0..BLEND_CHANNELS {
                    let mut x = self.cur[i] - self.raw[i];
                    let mut v = self.cur[i] - self.prv[i];
                    if BLEND_ANGULAR[i] {
                        x = wrap(x);
                        v = wrap(v);
                    }
                    v /= prev_dt;
                    let lim = 3.0 * x.abs() / bl.dur;
                    self.off[i] = x;
                    self.vel[i] = if v * x > 0.0 {
                        v.signum() * v.abs().min(lim * 0.5)
                    } else {
                        v.signum() * v.abs().min(lim)
                    };
                }
            }
            bl.t += dt;
            let qa = quintic(bl.dur, bl.t);
            let qb = quintic(bl.dur * 1.6, bl.t);
            let qf = quintic((bl.dur * 0.45).max(0.05), bl.t);
            for i in 0..BLEND_CHANNELS {
                let q = if (42..48).contains(&i) {
                    qb
                } else if i >= 62 {
                    qf
                } else {
                    qa
                };
                self.raw[i] += self.off[i] * q[0] + self.vel[i] * q[1];
            }
            pose.write_blend(&self.raw);
            pose.fx.zzz = pose.fx.zzz.clamp(0.0, 1.0);
            pose.fx.hearts = pose.fx.hearts.clamp(0.0, 1.0);
            pose.fx.stars = pose.fx.stars.clamp(0.0, 1.0);
            pose.fx.impact_l = pose.fx.impact_l.clamp(0.0, 1.0);
            pose.fx.impact_r = pose.fx.impact_r.clamp(0.0, 1.0);
            pose.fx.purr = pose.fx.purr.clamp(0.0, 1.0);
            pose.fx.meow = pose.fx.meow.clamp(0.0, 1.0);
            pose.fx.loud = pose.fx.loud.clamp(0.0, 1.0);
            pose.fx.dust = pose.fx.dust.clamp(0.0, 1.0);
            pose.fx.yawn = pose.fx.yawn.clamp(0.0, 1.0);
            pose.eyes.open = pose.eyes.open.clamp(0.0, 1.0);
            pose.eyes.happy = pose.eyes.happy.clamp(0.0, 1.0);
            pose.eyes.dizzy = pose.eyes.dizzy.clamp(0.0, 1.0);
            pose.eyes.squint = pose.eyes.squint.clamp(0.0, 1.0);
            pose.mouth.open = pose.mouth.open.clamp(0.0, 1.0);
            pose.mouth.grin = pose.mouth.grin.clamp(0.0, 1.0);
            pose.arm_l.curl = pose.arm_l.curl.clamp(0.0, 1.0);
            pose.arm_r.curl = pose.arm_r.curl.clamp(0.0, 1.0);
            pose.leg_l.curl = pose.leg_l.curl.clamp(0.0, 1.0);
            pose.leg_r.curl = pose.leg_r.curl.clamp(0.0, 1.0);
            if pose.root.roll == 0.0 {
                pose.leg_l.y = pose.leg_l.y.max(0.0);
                pose.leg_r.y = pose.leg_r.y.max(0.0);
            }
            self.bl = if bl.t >= bl.dur * 1.6 { None } else { Some(bl) };
        }
        self.prv = self.cur;
        self.cur = self.raw;
        self.last_dt = dt;

        // 9a. Independent forehead Loading spinner overlay (exact CatCursor smooth fade-in/out over ANY pose,
        //     including Walk/Run/Fly/Punch/Sleep!)
        self.spin_a += ((if is_load { 1.0 } else { 0.0 }) - self.spin_a) * (1.0 - (-dt / 0.06).exp());
        if self.spin_a < 0.004 {
            self.spin_a = 0.0;
            self.spin_t = 0.0;
        } else {
            self.spin_t = (self.spin_t + dt * self.spin_rate).rem_euclid(1.0);
        }
        pose.spinner.alpha = (self.spin_a * 1.02).min(1.0);
        pose.spinner.phase = self.spin_t;

        // Continuous hypnotic dizzy spiral eye spin (CatCursor-inspired, seamless through blend-in/out!)
        if pose.eyes.dizzy > 0.01 {
            self.eyes_phase = (self.eyes_phase + dt * 1.35 * TAU).rem_euclid(TAU);
            pose.eyes.phase = self.eyes_phase;
        } else {
            self.eyes_phase = 0.0;
        }

        // 9b. Exact CatCursor secondary head/ear/tail inertia (`LagState`) + cursor gaze (`LookState`)!
        self.secondary(&mut pose, dt, vp, t_pt_x, t_pt_z);

        // 9c. Exact CatCursor wake hop & rapid turn hop!
        self.hop = (self.hop - dt / 0.3).max(0.0);
        let turn_hop = if self.active.is_none()
            && !self.sleeping
            && !self.roll_active
            && !self.loading_pose_active
            && !self.toy_kick_active
            && self.idle_walk.is_none()
            && self.idle_mode == ClipId::Idle
        {
            4.5 * ss(9.0, 15.0, self.yaw_v.abs())
        } else {
            0.0
        };
        let lift = 11.0 * (PI * self.hop).sin() + turn_hop;
        if lift > 0.0 {
            pose.root.y += lift;
            pose.shadow.scale *= 1.0 - 0.012 * lift;
            pose.shadow.alpha *= 1.0 - 0.015 * lift;
        }

        // 9d. World-pinned bipedal feet (`place_feet` tracks feet during locomotion too so `match_phase` stays accurate!)
        let grounded_stand = self.active.is_none()
            && self.punch.is_none()
            && !self.sleeping
            && !self.roll_active
            && !self.loading_pose_active
            && !self.toy_kick_active
            && self.gait == Gait::Idle
            && self.idle_mode == ClipId::Idle;
        self.place_feet(&mut pose, dt, grounded_stand, lift);

        // 9e. Exact CatCursor hand target-lock (locks Grip hands to cursor/toy & Punch hands to exact click spot!)
        self.apply_hand_targets(&mut pose, t_pt_x, t_pt_z);

        // 9f. Apply live steering heading `self.yaw` cleanly after all local-space layers!
        pose.root.yaw += self.yaw;

        // 10. Emit StateChanged event for SoundEngine
        if final_state != self.last_state {
            let prev = self.last_state;
            self.last_state = final_state;
            self.events.push(BuddyEvent::StateChanged {
                state: final_state,
                prev,
            });
        }

        // 11. Exact CatCursor 4-substep spring-damper Hat/Sprout physics (`wn = 16.5, zeta = 0.42`)!
        let (sy_h, cy_h) = self.yaw.sin_cos();
        let lv_fwd = self.vx * sy_h + self.vz * cy_h;
        let lv_side = self.vx * cy_h - self.vz * sy_h;
        let tx = (-lv_side * 0.024 - self.yaw_v * 1.25 - pose.head.roll * 9.5 - pose.root.roll * 7.5)
            .clamp(-13.5, 13.5);
        let tz = (-lv_fwd * 0.025 + pose.head.pitch * 8.5).clamp(-13.5, 13.5);
        let ty = (-lift * 0.35 - self.yaw_v.abs() * 0.35).clamp(-8.0, 6.0);
        let wn = 16.5;
        let damp = 2.0 * 0.42 * wn;
        let hh = dt * 0.25;
        for _ in 0..4 {
            let ax = wn * wn * (tx - self.hat.x) - damp * self.hat.vx;
            let ay = wn * wn * (ty - self.hat.y) - damp * self.hat.vy;
            let az = wn * wn * (tz - self.hat.z) - damp * self.hat.vz;
            self.hat.vx += ax * hh;
            self.hat.vy += ay * hh;
            self.hat.vz += az * hh;
            self.hat.x = (self.hat.x + self.hat.vx * hh).clamp(-15.0, 15.0);
            self.hat.y = (self.hat.y + self.hat.vy * hh).clamp(-9.0, 7.0);
            self.hat.z = (self.hat.z + self.hat.vz * hh).clamp(-15.0, 15.0);
        }

        let screen_x = self.sx(self.rx);
        let screen_y = self.sy(self.rz);
        let away = (self.ptr_x - screen_x).hypot(self.ptr_y - screen_y);
        let grip = self.grip.filter(|g| g.g > 0.02).map(|g| GripInfo {
            x: self.sx(g.x),
            y: self.sy(g.z),
            g: g.g,
            on: g.on,
        });

        BuddyFrame {
            pose,
            x: screen_x,
            y: screen_y,
            scale: self.scale,
            state: final_state,
            hotspot: (self.ptr_x, self.ptr_y),
            grip,
            away,
            hat_sway: [self.hat.x, self.hat.y, self.hat.z],
        }
    }

    /// Layered upper-body Punch blender (bipedal counterpart to CatCursor's `paw_layer`, evaluated at `yaw = 0.0`):
    /// latches exact click target `(hx, hz)` at `HIT_TIME` so `apply_hand_targets` hits dead-on the click point!
    fn apply_punch_layer(&mut self, p: &mut Pose, dt: f64) -> Option<&'static str> {
        let Some(mut pw) = self.punch else {
            return None;
        };
        let clip = pw.side.punch_clip();
        let dur = self.clips.clip_duration(clip).max(0.16);
        let hurry = if !self.punch_q.is_empty() { 1.7 } else { 1.0 };
        pw.t += dt / dur * if pw.t < HIT_TIME { hurry } else { hurry * 1.25 };

        if pw.t >= HIT_TIME && !pw.hit {
            pw.hit = true;
            pw.hx = Some(self.hp_x);
            pw.hz = Some(self.hp_z);
            self.events.push(BuddyEvent::Hit {
                side: pw.side,
                x: self.sx(self.hp_x),
                y: self.sy(self.hp_z),
            });
        }

        if !self.punch_q.is_empty() && pw.hit && pw.t > HIT_TIME + 0.08 {
            if let Some(next_side) = self.punch_q.pop_front() {
                pw = ActivePunch {
                    side: next_side,
                    t: 0.10,
                    hit: false,
                    chained: true,
                    hx: None,
                    hz: None,
                    mv: pw.mv,
                };
                self.start_blend(0.07);
            }
        }

        if pw.t >= 1.0 {
            self.punch = None;
            self.still_time = 0.0;
            return None;
        }

        let clip = pw.side.punch_clip();
        let a_pose = self.clips.pose(clip, pw.t, 0.0);
        let z_pose = self.clips.pose(clip, 0.0, 0.0);

        let mv_target = if self.gait == Gait::Idle { 0.0 } else { 1.0 };
        let q = match pw.mv {
            Some(prev) => prev + (mv_target - prev) * (1.0 - (-dt / 0.05).exp()),
            None => mv_target,
        };
        pw.mv = Some(q);
        self.punch = Some(pw);

        let e = (if pw.chained {
            1.0
        } else {
            ss(0.0, 0.10, pw.t)
        }) * (1.0 - ss(0.76, 1.0, pw.t));

        // Striking arm(s) blend cleanly to punch target; non-striking arm keeps live run swing with gentle recoil!
        let hit_l = matches!(pw.side, ActionSide::Left | ActionSide::Both);
        let hit_r = matches!(pw.side, ActionSide::Right | ActionSide::Both);
        if hit_l {
            p.arm_l.x = mix(p.arm_l.x, a_pose.arm_l.x, e);
            p.arm_l.y = mix(p.arm_l.y, a_pose.arm_l.y, e);
            p.arm_l.z = mix(p.arm_l.z, a_pose.arm_l.z, e);
            p.arm_l.curl = mix(p.arm_l.curl, a_pose.arm_l.curl, e);
        } else {
            let w = (1.0 - 0.55 * q) * e;
            p.arm_l.x += (a_pose.arm_l.x - z_pose.arm_l.x) * w;
            p.arm_l.y += (a_pose.arm_l.y - z_pose.arm_l.y) * w;
            p.arm_l.z += (a_pose.arm_l.z - z_pose.arm_l.z) * w;
            p.arm_l.curl += (a_pose.arm_l.curl - z_pose.arm_l.curl) * w;
        }
        if hit_r {
            p.arm_r.x = mix(p.arm_r.x, a_pose.arm_r.x, e);
            p.arm_r.y = mix(p.arm_r.y, a_pose.arm_r.y, e);
            p.arm_r.z = mix(p.arm_r.z, a_pose.arm_r.z, e);
            p.arm_r.curl = mix(p.arm_r.curl, a_pose.arm_r.curl, e);
        } else {
            let w = (1.0 - 0.55 * q) * e;
            p.arm_r.x += (a_pose.arm_r.x - z_pose.arm_r.x) * w;
            p.arm_r.y += (a_pose.arm_r.y - z_pose.arm_r.y) * w;
            p.arm_r.z += (a_pose.arm_r.z - z_pose.arm_r.z) * w;
            p.arm_r.curl += (a_pose.arm_r.curl - z_pose.arm_r.curl) * w;
        }

        // Legs stay 100% locomotion-driven while moving (`q = 1`), and brace cleanly when standing (`q = 0`)!
        let wl = (1.0 - q) * e;
        p.leg_l.x += (a_pose.leg_l.x - z_pose.leg_l.x) * wl;
        p.leg_l.y += (a_pose.leg_l.y - z_pose.leg_l.y) * wl;
        p.leg_l.z += (a_pose.leg_l.z - z_pose.leg_l.z) * wl;
        p.leg_l.curl += (a_pose.leg_l.curl - z_pose.leg_l.curl) * wl;
        p.leg_r.x += (a_pose.leg_r.x - z_pose.leg_r.x) * wl;
        p.leg_r.y += (a_pose.leg_r.y - z_pose.leg_r.y) * wl;
        p.leg_r.z += (a_pose.leg_r.z - z_pose.leg_r.z) * wl;
        p.leg_r.curl += (a_pose.leg_r.curl - z_pose.leg_r.curl) * wl;

        // Root / Pelvis / Chest / Head / Ears / Tail additive punch impulse (attenuated during locomotion!)
        let wr = (1.0 - 0.60 * q) * e;
        p.root.x += (a_pose.root.x - z_pose.root.x) * wr;
        p.root.y += (a_pose.root.y - z_pose.root.y) * wr;
        p.root.z += (a_pose.root.z - z_pose.root.z) * wr;
        p.root.pitch += (a_pose.root.pitch - z_pose.root.pitch) * wr;
        p.root.roll += (a_pose.root.roll - z_pose.root.roll) * wr;
        p.root.pivot_y += (a_pose.root.pivot_y - z_pose.root.pivot_y) * wr;
        p.root.squash += (a_pose.root.squash - z_pose.root.squash) * wr;

        let wp = (1.0 - 0.55 * q) * e;
        p.pelvis.x += (a_pose.pelvis.x - z_pose.pelvis.x) * wp;
        p.pelvis.y += (a_pose.pelvis.y - z_pose.pelvis.y) * wp;
        p.pelvis.z += (a_pose.pelvis.z - z_pose.pelvis.z) * wp;
        p.pelvis.roll += (a_pose.pelvis.roll - z_pose.pelvis.roll) * wp;

        let wc = (1.0 - 0.30 * q) * e;
        p.chest.x += (a_pose.chest.x - z_pose.chest.x) * wc;
        p.chest.y += (a_pose.chest.y - z_pose.chest.y) * wc;
        p.chest.z += (a_pose.chest.z - z_pose.chest.z) * wc;
        p.chest.roll += (a_pose.chest.roll - z_pose.chest.roll) * wc;

        let wo = (1.0 - 0.15 * q) * e;
        p.head.x += (a_pose.head.x - z_pose.head.x) * wo;
        p.head.y += (a_pose.head.y - z_pose.head.y) * wo;
        p.head.z += (a_pose.head.z - z_pose.head.z) * wo;
        p.head.yaw += (a_pose.head.yaw - z_pose.head.yaw) * wo;
        p.head.pitch += (a_pose.head.pitch - z_pose.head.pitch) * wo;
        p.head.roll += (a_pose.head.roll - z_pose.head.roll) * wo;
        p.ear_l.pitch += (a_pose.ear_l.pitch - z_pose.ear_l.pitch) * wo;
        p.ear_l.splay += (a_pose.ear_l.splay - z_pose.ear_l.splay) * wo;
        p.ear_r.pitch += (a_pose.ear_r.pitch - z_pose.ear_r.pitch) * wo;
        p.ear_r.splay += (a_pose.ear_r.splay - z_pose.ear_r.splay) * wo;

        let wt = (1.0 - 0.50 * q) * e;
        p.tail.lift += (a_pose.tail.lift - z_pose.tail.lift) * wt;
        p.tail.side += (a_pose.tail.side - z_pose.tail.side) * wt;
        p.tail.curl_up += (a_pose.tail.curl_up - z_pose.tail.curl_up) * wt;
        p.tail.curl_side += (a_pose.tail.curl_side - z_pose.tail.curl_side) * wt;

        // Expression & Impact star FX
        p.eyes.squint = p.eyes.squint.max(a_pose.eyes.squint * e);
        p.mouth.grin = p.mouth.grin.max(a_pose.mouth.grin * e);
        p.mouth.open = p.mouth.open.max(a_pose.mouth.open * e);
        p.fx.impact_l = p.fx.impact_l.max(a_pose.fx.impact_l);
        p.fx.impact_r = p.fx.impact_r.max(a_pose.fx.impact_r);

        Some(clip.name())
    }
}
