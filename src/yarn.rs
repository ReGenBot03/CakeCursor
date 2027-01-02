use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI, TAU};

use crate::canvas::{Canvas2d, Rgba};
use crate::character::ToyKind;
use crate::controller::{ActionSide, BuddyFrame};
use crate::rig::{ce, se};

#[derive(Clone, Copy, Debug)]
pub struct MonitorRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl MonitorRect {
    pub fn center(self) -> (f64, f64) {
        ((self.left + self.right) * 0.5, (self.top + self.bottom) * 0.5)
    }

    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OuterWall {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub nx: f64,
    pub ny: f64,
}

pub const CORNER_HOLE_RADIUS: f64 = 100.0;

#[derive(Clone, Copy, Debug)]
pub struct CornerHole {
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
    pub pocket_x: f64,
    pub pocket_y: f64,
    pub monitor_idx: usize,
    pub open: f64,
    pub want_open: f64,
    pub radius: f64,
}

impl CornerHole {
    pub fn sector_angles(&self) -> (f64, f64) {
        if self.dx >= 0.0 && self.dy >= 0.0 {
            (0.0, FRAC_PI_2)
        } else if self.dx < 0.0 && self.dy >= 0.0 {
            (FRAC_PI_2, PI)
        } else if self.dx < 0.0 && self.dy < 0.0 {
            (PI, 3.0 * FRAC_PI_2)
        } else {
            (3.0 * FRAC_PI_2, TAU)
        }
    }

    pub fn bounding_box(&self) -> [f64; 4] {
        let ext = self.radius + 8.0;
        let x1 = self.x + self.dx * ext;
        let y1 = self.y + self.dy * ext;
        [
            self.x.min(x1) - 4.0,
            self.y.min(y1) - 4.0,
            self.x.max(x1) + 4.0,
            self.y.max(y1) + 4.0,
        ]
    }

    pub fn draw(&self, ctx: &mut Canvas2d, offset_x: f64, offset_y: f64) {
        if self.open < 0.02 {
            return;
        }
        let ease = 1.0 - (1.0 - self.open.clamp(0.0, 1.0)).powi(3);
        let vx = self.x - offset_x;
        let vy = self.y - offset_y;
        let r_cur = self.radius * ease;
        if r_cur < 2.0 {
            return;
        }
        let (start_a, end_a) = self.sector_angles();
        let draw_sector = |c: &mut Canvas2d, rad: f64, col: Rgba| {
            c.begin_path();
            c.move_to(vx, vy);
            c.arc(vx, vy, rad, start_a, end_a);
            c.close_path();
            c.set_fill_style(col);
            c.fill();
        };

        ctx.save();
        draw_sector(ctx, r_cur + 5.5, Rgba::rgba(12, 14, 20, (0.26 * ease) as f32));
        draw_sector(ctx, r_cur + 2.4, Rgba::rgba(78, 82, 96, (0.86 * ease) as f32));
        draw_sector(ctx, r_cur, Rgba::rgba(11, 11, 16, (0.96 * ease) as f32));
        draw_sector(ctx, r_cur * 0.68, Rgba::rgba(3, 3, 6, (0.98 * ease) as f32));

        ctx.begin_path();
        ctx.arc(vx, vy, r_cur + 1.2, start_a, end_a);
        ctx.set_stroke_style(Rgba::rgba(126, 134, 156, (0.55 * ease) as f32));
        ctx.set_line_width(1.6);
        ctx.stroke();
        ctx.restore();
    }
}

#[derive(Clone, Debug, Default)]
pub struct MonitorLayout {
    pub monitors: Vec<MonitorRect>,
    pub walls: Vec<OuterWall>,
    pub corners: Vec<CornerHole>,
}

impl MonitorLayout {
    pub fn from_monitors(monitors: Vec<MonitorRect>, ball_r: f64) -> Self {
        let mut xs: Vec<f64> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        for m in &monitors {
            xs.push(m.left);
            xs.push(m.right);
            ys.push(m.top);
            ys.push(m.bottom);
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let dedup = |v: &mut Vec<f64>| {
            let mut out: Vec<f64> = Vec::with_capacity(v.len());
            for &val in v.iter() {
                if out.last().map(|&p| (val - p).abs() > 1.0).unwrap_or(true) {
                    out.push(val);
                }
            }
            *v = out;
        };
        dedup(&mut xs);
        dedup(&mut ys);

        let nx = xs.len().saturating_sub(1);
        let ny = ys.len().saturating_sub(1);
        if nx == 0 || ny == 0 {
            return Self {
                monitors,
                walls: Vec::new(),
                corners: Vec::new(),
            };
        }

        let mut grid: Vec<Vec<Option<usize>>> = vec![vec![None; nx]; ny];
        for iy in 0..ny {
            let my = (ys[iy] + ys[iy + 1]) * 0.5;
            for ix in 0..nx {
                let mx = (xs[ix] + xs[ix + 1]) * 0.5;
                for (mi, m) in monitors.iter().enumerate() {
                    if m.contains(mx, my) {
                        grid[iy][ix] = Some(mi);
                        break;
                    }
                }
            }
        }

        let cell = |ix: isize, iy: isize| -> Option<usize> {
            if ix < 0 || iy < 0 || ix >= nx as isize || iy >= ny as isize {
                None
            } else {
                grid[iy as usize][ix as usize]
            }
        };

        let mut walls = Vec::new();
        for ix in 0..=nx {
            let x = xs[ix];
            for iy in 0..ny {
                let left_in = cell(ix as isize - 1, iy as isize).is_some();
                let right_in = cell(ix as isize, iy as isize).is_some();
                if left_in != right_in {
                    walls.push(OuterWall {
                        x0: x,
                        y0: ys[iy],
                        x1: x,
                        y1: ys[iy + 1],
                        nx: if right_in { 1.0 } else { -1.0 },
                        ny: 0.0,
                    });
                }
            }
        }
        for iy in 0..=ny {
            let y = ys[iy];
            for ix in 0..nx {
                let top_in = cell(ix as isize, iy as isize - 1).is_some();
                let bot_in = cell(ix as isize, iy as isize).is_some();
                if top_in != bot_in {
                    walls.push(OuterWall {
                        x0: xs[ix],
                        y0: y,
                        x1: xs[ix + 1],
                        y1: y,
                        nx: 0.0,
                        ny: if bot_in { 1.0 } else { -1.0 },
                    });
                }
            }
        }

        let mut corners = Vec::new();
        let _ = (ball_r, FRAC_1_SQRT_2);
        let inset = 34.0;
        let hole_r = CORNER_HOLE_RADIUS;
        for iy in 0..=ny {
            for ix in 0..=nx {
                let nw = cell(ix as isize - 1, iy as isize - 1);
                let ne = cell(ix as isize, iy as isize - 1);
                let sw = cell(ix as isize - 1, iy as isize);
                let se_c = cell(ix as isize, iy as isize);
                let count = nw.is_some() as usize
                    + ne.is_some() as usize
                    + sw.is_some() as usize
                    + se_c.is_some() as usize;
                if count != 1 {
                    continue;
                }
                let (dx, dy, mon_idx) = if let Some(mi) = se_c {
                    (1.0, 1.0, mi)
                } else if let Some(mi) = sw {
                    (-1.0, 1.0, mi)
                } else if let Some(mi) = ne {
                    (1.0, -1.0, mi)
                } else if let Some(mi) = nw {
                    (-1.0, -1.0, mi)
                } else {
                    continue;
                };
                let vx = xs[ix];
                let vy = ys[iy];
                corners.push(CornerHole {
                    x: vx,
                    y: vy,
                    dx,
                    dy,
                    pocket_x: vx + dx * inset,
                    pocket_y: vy + dy * inset,
                    monitor_idx: mon_idx,
                    open: 0.0,
                    want_open: 0.0,
                    radius: hole_r,
                });
            }
        }

        Self {
            monitors,
            walls,
            corners,
        }
    }

    pub fn update_radii(&mut self, _ball_r: f64) {
        let inset = 34.0;
        for c in &mut self.corners {
            c.pocket_x = c.x + c.dx * inset;
            c.pocket_y = c.y + c.dy * inset;
            c.radius = CORNER_HOLE_RADIUS;
        }
    }

    pub fn nearest_point_inside(&self, x: f64, y: f64, margin: f64) -> (f64, f64) {
        if self.monitors.is_empty() {
            return (x, y);
        }
        let mut best = (x, y);
        let mut best_d2 = f64::INFINITY;
        for m in &self.monitors {
            let cx = x.clamp(m.left + margin, (m.right - margin).max(m.left + margin));
            let cy = y.clamp(m.top + margin, (m.bottom - margin).max(m.top + margin));
            let d2 = (x - cx).powi(2) + (y - cy).powi(2);
            if d2 < best_d2 {
                best_d2 = d2;
                best = (cx, cy);
            }
        }
        best
    }

    pub fn contains_any(&self, x: f64, y: f64) -> bool {
        self.monitors.iter().any(|m| m.contains(x, y))
    }

    pub fn step_holes(&mut self, dt: f64) {
        for c in &mut self.corners {
            let tau = if c.want_open > c.open { 0.08 } else { 0.22 };
            c.open += (c.want_open - c.open) * (1.0 - (-dt / tau).exp());
            if c.open < 0.005 && c.want_open == 0.0 {
                c.open = 0.0;
            }
            c.want_open = 0.0;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToyHitZone {
    Miss,
    Center,
    Rim,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToyStepEvent {
    None,
    FellIntoHole,
    Respawned,
}

pub struct YarnBall {
    pub kind: ToyKind,
    pub x: f64,
    pub z: f64,
    pub y: f64,
    pub vx: f64,
    pub vz: f64,
    pub vy: f64,
    pub r: f64,
    pub tail: Vec<(f64, f64)>,
    m: [f64; 9],
    box_x0: f64,
    box_x1: f64,
    box_z0: f64,
    box_z1: f64,
    placed: bool,
    strands: Vec<Vec<[f64; 3]>>,
    last_buddy: Option<(f64, f64)>,
    pub under_buddy: bool,
    pub sticker_col: Option<Rgba>,
    pub fall_hole: Option<(usize, f64)>,
    pub draw_scale: f64,
}

impl Default for YarnBall {
    fn default() -> Self {
        Self::new()
    }
}

impl YarnBall {
    pub fn new() -> Self {
        let mut strands = Vec::new();
        for f in 0..3 {
            for side in [1.0, -1.0] {
                for k in -2..=2 {
                    let axis = (f + 1) % 3;
                    let d = k as f64 * 0.27;
                    let q = (1.0 - d * d).sqrt();
                    let mut line = Vec::new();
                    for i in -9..=9 {
                        let a = i as f64 / 9.0 * 0.86;
                        let mut p = [0.0; 3];
                        p[axis] = d;
                        p[f] = side * q * a.cos();
                        p[3 - f - axis] = q * a.sin();
                        if p[f].abs() >= p[axis].abs().max(p[3 - f - axis].abs()) - 0.03 {
                            line.push(p);
                        }
                    }
                    if line.len() > 1 {
                        strands.push(line);
                    }
                }
            }
        }
        let mut ball = Self {
            kind: ToyKind::Yarn,
            x: 0.0,
            z: 0.0,
            y: 0.0,
            vx: 0.0,
            vz: 0.0,
            vy: 0.0,
            r: 20.0,
            tail: Vec::new(),
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            box_x0: 0.0,
            box_x1: 1000.0,
            box_z0: 0.0,
            box_z1: 1000.0,
            placed: false,
            strands,
            last_buddy: None,
            under_buddy: false,
            sticker_col: Some(Rgba::from_hex(0xF6F6F3)),
            fall_hole: None,
            draw_scale: 1.0,
        };
        ball.roll(4.0, 6.0);
        ball
    }

    pub fn new_with_kind(kind: ToyKind) -> Self {
        let mut b = Self::new();
        b.kind = kind;
        b
    }

    pub fn set_sticker_color(&mut self, col: Option<Rgba>) {
        self.sticker_col = col;
    }

    pub fn set_rot_y(&mut self, yaw: f64) {
        let c = yaw.cos();
        let s = yaw.sin();
        self.m = [c, 0.0, s, 0.0, 1.0, 0.0, -s, 0.0, c];
    }

    /// Deterministic quantized hash of everything that affects this toy's rendered bitmap pixels
    /// relative to surface origin `(x0, y0)`. When unchanged between frames, `draw()` can be skipped!
    pub fn visual_hash(&self, x0: i32, y0: i32) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        let q = |v: f64, k: f64| -> u64 { (v * k).round() as i64 as u64 };
        mix(self.kind as u64);
        mix(q(self.r, 100.0));
        mix(q(self.draw_scale, 500.0));
        mix(q(self.x - x0 as f64, 16.0));
        mix(q(self.z * se() - y0 as f64, 16.0));
        mix(q(self.y, 16.0));
        for &mv in &self.m {
            mix(q(mv, 500.0));
        }
        match self.sticker_col {
            Some(c) => {
                mix(1);
                mix(((c.r as u64) << 16) | ((c.g as u64) << 8) | (c.b as u64));
            }
            None => mix(0),
        }
        mix(self.fall_hole.is_some() as u64);
        if self.kind == ToyKind::Yarn {
            mix(self.tail.len() as u64);
            for &(tx, tz) in &self.tail {
                mix(q(tx - x0 as f64, 8.0));
                mix(q(tz * se() - y0 as f64, 8.0));
            }
        }
        h
    }

    pub fn set_bounds(&mut self, left: f64, w: f64, top: f64, bottom: f64, scale: f64, reset: bool) {
        let se_v = se();
        self.r = 17.0 * scale;
        if reset {
            self.placed = false;
            self.tail.clear();
            self.vx = 0.0;
            self.vz = 0.0;
            self.vy = 0.0;
            self.y = 0.0;
        }
        let m = self.r + 8.0;
        self.box_x0 = left + m;
        self.box_x1 = (left + w - m - self.r * 0.4).max(self.box_x0 + 10.0);
        self.box_z0 = (top + m * 1.2) / se_v;
        self.box_z1 = ((bottom - self.r * 0.6) / se_v).max(self.box_z0 + 10.0);
        if !self.placed {
            self.placed = true;
            self.x = left + w * 0.62;
            self.z = (top + (bottom - top) * 0.68) / se_v;
            self.tail.clear();
            for i in 0..15 {
                self.tail.push((
                    self.x + self.r * 0.2 + i as f64 * self.r * 0.2,
                    self.z + self.r * 0.5 + (i as f64 * 0.62).sin() * self.r * 0.42,
                ));
            }
        }
        self.x = self.x.clamp(self.box_x0, self.box_x1);
        self.z = self.z.clamp(self.box_z0, self.box_z1);
    }

    pub fn summon_to(&mut self, screen_x: f64, screen_y: f64) {
        let se_v = se();
        self.x = screen_x.clamp(self.box_x0, self.box_x1);
        self.z = (screen_y / se_v).clamp(self.box_z0, self.box_z1);
        self.y = 40.0;
        self.vx = 0.0;
        self.vz = 0.0;
        self.vy = 0.0;
        self.fall_hole = None;
        self.draw_scale = 1.0;
        self.tail.clear();
        for i in 0..15 {
            self.tail.push((
                self.x + self.r * 0.2 + i as f64 * self.r * 0.2,
                self.z + self.r * 0.5 + (i as f64 * 0.62).sin() * self.r * 0.42,
            ));
        }
    }

    pub fn hit_zone(&self, px: f64, py: f64) -> ToyHitZone {
        if self.fall_hole.is_some() {
            return ToyHitZone::Miss;
        }
        let (cx, cy) = self.center();
        let d = (px - cx).hypot(py - cy);
        let toy_edge = self.r + 3.6;
        if d <= toy_edge {
            return ToyHitZone::Center;
        }
        let se_v = se();
        if self.kind == ToyKind::Yarn
            && self
                .tail
                .iter()
                .any(|&(tx, tz)| (px - tx).hypot(py - tz * se_v) < 12.0)
        {
            return ToyHitZone::Center;
        }
        if d <= toy_edge + 20.0 {
            return ToyHitZone::Rim;
        }
        ToyHitZone::Miss
    }

    pub fn kick_from_rim_click(
        &mut self,
        click_x: f64,
        click_y: f64,
        buddy_yaw: f64,
        scale: f64,
    ) -> ActionSide {
        let se_v = se();
        let (cx, cy) = self.center();
        let dx = click_x - cx;
        let dz = (click_y - cy) / se_v;
        let dl = dx.hypot(dz).max(1e-6);
        let ux = dx / dl;
        let uz = dz / dl;

        // Always launch ball cleanly in the character's facing direction with identical travel power!
        let fx = buddy_yaw.sin();
        let fz = buddy_yaw.cos();
        let rx = fz;
        let rz = -fx;
        let dot_r = ux * rx + uz * rz;
        let power = 920.0 + 180.0 * scale;

        self.vx = 0.0;
        self.vz = 0.0;
        self.push(fx * power, fz * power, 195.0);
        if dot_r >= 0.0 {
            ActionSide::Right
        } else {
            ActionSide::Left
        }
    }

    pub fn roll(&mut self, dx: f64, dz: f64) {
        let l = dx.hypot(dz);
        if l < 1e-4 {
            return;
        }
        let a = l / self.r;
        let ux = dz / l;
        let uz = -dx / l;
        let (s, c) = a.sin_cos();
        let t = 1.0 - c;
        let rot = [
            t * ux * ux + c,
            -s * uz,
            t * ux * uz,
            s * uz,
            c,
            -s * ux,
            t * ux * uz,
            s * ux,
            t * uz * uz + c,
        ];
        let m = self.m;
        let mut o = [0.0; 9];
        for i in 0..3 {
            for j in 0..3 {
                o[i * 3 + j] =
                    rot[i * 3] * m[j] + rot[i * 3 + 1] * m[3 + j] + rot[i * 3 + 2] * m[6 + j];
            }
        }
        self.m = o;
    }

    pub fn push(&mut self, vx: f64, vz: f64, up: f64) {
        self.vx += vx;
        self.vz += vz;
        self.vy = self.vy.max(up);
        let v = self.vx.hypot(self.vz);
        let cap = 1500.0;
        if v > cap {
            self.vx *= cap / v;
            self.vz *= cap / v;
        }
    }

    pub fn on_punch_hit(&mut self, side: ActionSide, hx: f64, hy: f64, scale: f64, yaw: f64) {
        let se_v = se();
        let dx = self.x - hx;
        let dz = self.z - hy / se_v;
        let d = dx.hypot(dz);
        if d > self.r + 32.0 * scale {
            return;
        }
        let turn = match side {
            ActionSide::Both => 0.0,
            ActionSide::Left => -0.18,
            ActionSide::Right => 0.18,
        };
        let a = yaw + turn;
        let k = if d > 4.0 { 0.45 / d } else { 0.0 };
        let vx = a.sin() + dx * k;
        let vz = a.cos() + dz * k;
        let l = vx.hypot(vz).max(1e-9);
        let power = (780.0 + 170.0 * scale) * if side == ActionSide::Both { 1.4 } else { 1.0 };
        self.vx *= 0.2;
        self.vz *= 0.2;
        self.push(vx / l * power, vz / l * power, 210.0);
    }

    pub fn carry(&mut self, x: f64, z: f64, dt: f64) {
        let dx = x - self.x;
        let dz = z - self.z;
        let q = 1.0 - (-dt / 0.06).exp();
        let k = 1.0 / dt.max(0.004);
        self.x = x;
        self.z = z;
        self.y = 0.0;
        self.vy = 0.0;
        self.roll(dx, dz);
        self.vx += (dx * k - self.vx) * q;
        self.vz += (dz * k - self.vz) * q;
        self.last_buddy = None;
    }

    pub fn bump(&mut self, frame: &BuddyFrame, dt: f64) {
        let se_v = se();
        let s = frame.scale;
        let yaw = frame.pose.root.yaw;
        let z = frame.y / se_v;
        let cx = frame.x + yaw.sin() * 6.0 * s;
        let cz = z + yaw.cos() * 6.0 * s;
        let (vx, vz) = match self.last_buddy {
            Some((lx, lz)) if dt > 1e-5 => ((frame.x - lx) / dt, (z - lz) / dt),
            _ => (0.0, 0.0),
        };
        self.last_buddy = Some((frame.x, z));
        if self.y > self.r * 1.5 {
            return;
        }
        let dx = self.x - cx;
        let dz = self.z - cz;
        let d = dx.hypot(dz);
        // Generous body + foot clearance so the buddy bumps & rolls the ball away instead of walking onto it!
        let gap = 24.0 * s + self.r;
        if d >= gap {
            return;
        }
        let (nx, nz) = if d > 1e-3 {
            (dx / d, dz / d)
        } else {
            let v_len = vx.hypot(vz);
            if v_len > 1.0 {
                (vx / v_len, vz / v_len)
            } else {
                (yaw.sin(), yaw.cos())
            }
        };
        let inward = (vx - self.vx) * nx + (vz - self.vz) * nz;
        self.x += nx * (gap - d);
        self.z += nz * (gap - d);
        let push_sp = (inward * 1.15).max(115.0);
        if inward > -20.0 {
            self.push(
                nx * push_sp,
                nz * push_sp,
                if inward > 500.0 { 90.0 } else { 0.0 },
            );
        }
    }

    pub fn clear_buddy_vel(&mut self) {
        self.last_buddy = None;
    }

    pub fn step_with_layout(
        &mut self,
        dt: f64,
        held: bool,
        layout: &mut MonitorLayout,
    ) -> ToyStepEvent {
        let se_v = se();
        if let Some((hole_idx, mut t)) = self.fall_hole {
            t += dt / 0.44;
            if let Some(hole) = layout.corners.get_mut(hole_idx) {
                hole.want_open = 1.0;
                let tx = hole.pocket_x;
                let tz = hole.pocket_y / se_v;
                let k = 1.0 - (-dt / 0.05).exp();
                let dx = (tx - self.x) * k;
                let dz = (tz - self.z) * k;
                self.x += dx;
                self.z += dz;
                self.roll(dx * 2.2 + 12.0 * dt, dz * 2.2 - 10.0 * dt);
                self.y = (self.y - 240.0 * dt).max(0.0);
                self.draw_scale = (1.0 - t.clamp(0.0, 1.0)).powf(1.25).max(0.04);
                if t >= 1.0 {
                    let mon_idx = hole.monitor_idx;
                    let (rx, ry) = layout
                        .monitors
                        .get(mon_idx)
                        .or_else(|| layout.monitors.first())
                        .map(|m| m.center())
                        .unwrap_or((
                            (self.box_x0 + self.box_x1) * 0.5,
                            (self.box_z0 + self.box_z1) * 0.5 * se_v,
                        ));
                    self.fall_hole = None;
                    self.draw_scale = 1.0;
                    self.x = rx;
                    self.z = ry / se_v;
                    self.y = 82.0;
                    self.vx = 0.0;
                    self.vz = 0.0;
                    self.vy = 0.0;
                    self.tail.clear();
                    for i in 0..15 {
                        self.tail.push((
                            self.x + self.r * 0.2 + i as f64 * self.r * 0.2,
                            self.z + self.r * 0.5 + (i as f64 * 0.62).sin() * self.r * 0.42,
                        ));
                    }
                    return ToyStepEvent::Respawned;
                }
            } else {
                self.fall_hole = None;
                self.draw_scale = 1.0;
            }
            self.fall_hole = Some((hole_idx, t));
            return ToyStepEvent::None;
        }

        if held {
            self.draw_scale = 1.0;
            self.step_tail();
            return ToyStepEvent::None;
        }

        self.draw_scale += (1.0 - self.draw_scale) * (1.0 - (-dt / 0.08).exp());
        let v = self.vx.hypot(self.vz);
        if v > 0.0 {
            let n = (v * (-1.05 * dt).exp() - 46.0 * dt).max(0.0);
            let k = n / v;
            self.vx *= k;
            self.vz *= k;
            let dx = self.vx * dt;
            let dz = self.vz * dt;
            self.x += dx;
            self.z += dz;
            self.roll(dx, dz);
        }

        if self.y > 0.0 || self.vy > 0.0 {
            self.vy -= 1500.0 * dt;
            self.y += self.vy * dt;
            if self.y <= 0.0 {
                self.y = 0.0;
                let bounce = if self.kind == ToyKind::TennisBall {
                    0.58
                } else {
                    0.42
                };
                self.vy = if self.vy < -90.0 {
                    -self.vy * bounce
                } else {
                    0.0
                };
            }
        }

        let sx = self.x;
        let sy = self.z * se_v;
        let speed = self.vx.hypot(self.vz);
        let mut captured: Option<usize> = None;
        for (hi, hole) in layout.corners.iter_mut().enumerate() {
            let in_quad = (sx - hole.x) * hole.dx >= -8.0 && (sy - hole.y) * hole.dy >= -8.0;
            if !in_quad {
                continue;
            }
            let d = (sx - hole.x).hypot(sy - hole.y);
            let approach_r = hole.radius + 95.0;
            if d < approach_r {
                let proximity = 1.0 - ((d - hole.radius * 0.85) / 110.0).clamp(0.0, 1.0);
                if speed > 12.0 || d < hole.radius + 16.0 {
                    hole.want_open = hole.want_open.max(proximity.max(0.35));
                }
            }
            let capture_r = (hole.radius - self.r * 0.25).max(52.0);
            if d < capture_r && self.y < self.r * 1.8 && (speed > 12.0 || hole.open > 0.28) {
                hole.want_open = 1.0;
                captured = Some(hi);
            }
        }
        if let Some(hi) = captured {
            self.fall_hole = Some((hi, 0.0));
            self.vx *= 0.25;
            self.vz *= 0.25;
            return ToyStepEvent::FellIntoHole;
        }

        if !layout.walls.is_empty() {
            let margin_x = self.r + 6.0;
            let margin_top = self.r * 1.35 + 6.0;
            let margin_bot = self.r * 0.72 + 6.0;
            let wall_restitution = if self.kind == ToyKind::TennisBall {
                0.84
            } else {
                0.76
            };
            let mut cur_x = self.x;
            let mut cur_y = self.z * se_v;
            for w in &layout.walls {
                if w.nx != 0.0 {
                    if cur_y >= w.y0 - margin_top && cur_y <= w.y1 + margin_bot {
                        let signed_d = (cur_x - w.x0) * w.nx;
                        if signed_d < margin_x && signed_d > -self.r * 2.5 {
                            cur_x = w.x0 + w.nx * margin_x;
                            if self.vx * w.nx < 0.0 {
                                self.vx = -self.vx * wall_restitution;
                            }
                        }
                    }
                } else if w.ny != 0.0 {
                    let my = if w.ny > 0.0 { margin_top } else { margin_bot };
                    if cur_x >= w.x0 - margin_x && cur_x <= w.x1 + margin_x {
                        let signed_d = (cur_y - w.y0) * w.ny;
                        if signed_d < my && signed_d > -self.r * 2.5 {
                            cur_y = w.y0 + w.ny * my;
                            if self.vz * w.ny < 0.0 {
                                self.vz = -self.vz * wall_restitution;
                            }
                        }
                    }
                }
            }
            if !layout.contains_any(cur_x, cur_y) {
                let (nx, ny) = layout.nearest_point_inside(cur_x, cur_y, margin_x);
                cur_x = nx;
                cur_y = ny;
                self.vx *= -0.5;
                self.vz *= -0.5;
            }
            self.x = cur_x;
            self.z = cur_y / se_v;
        } else {
            if self.x < self.box_x0 && self.vx < 0.0 {
                self.x = self.box_x0;
                self.vx = self.vx.abs() * 0.76;
            }
            if self.x > self.box_x1 && self.vx > 0.0 {
                self.x = self.box_x1;
                self.vx = -self.vx.abs() * 0.76;
            }
            if self.z < self.box_z0 && self.vz < 0.0 {
                self.z = self.box_z0;
                self.vz = self.vz.abs() * 0.76;
            }
            if self.z > self.box_z1 && self.vz > 0.0 {
                self.z = self.box_z1;
                self.vz = -self.vz.abs() * 0.76;
            }
        }

        self.step_tail();
        ToyStepEvent::None
    }

    fn step_tail(&mut self) {
        let mut px = self.x;
        let mut pz = self.z;
        let mut gap = self.r * 0.55;
        for (i, p) in self.tail.iter_mut().enumerate() {
            let dx = p.0 - px;
            let dz = p.1 - pz;
            let l = dx.hypot(dz).max(1e-9);
            if l > gap {
                let nx = dx / l;
                let nz = dz / l;
                let k = (l - gap).min(gap) * 0.5 * (i as f64 * 0.75).sin();
                p.0 = px + nx * gap - nz * k;
                p.1 = pz + nz * gap + nx * k;
            }
            px = p.0;
            pz = p.1;
            gap = self.r * 0.24;
        }
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x, self.z * se() - (self.y + self.r) * ce())
    }

    pub fn bounding_box(&self) -> [f64; 4] {
        let se_v = se();
        let ce_v = ce();
        let mut x0 = self.x - self.r * 1.5;
        let mut x1 = self.x + self.r * 2.0 + self.y * 0.4;
        let mut y0 = self.z * se_v - (self.y + self.r * 2.45) * ce_v - 8.0;
        let mut y1 = self.z * se_v + self.r * 1.3;
        if self.kind == ToyKind::Yarn {
            for &(tx, tz) in &self.tail {
                x0 = x0.min(tx);
                x1 = x1.max(tx);
                y0 = y0.min(tz * se_v);
                y1 = y1.max(tz * se_v);
            }
        }
        [x0 - 10.0, y0 - 10.0, x1 + 10.0, y1 + 10.0]
    }

    pub fn draw(&self, ctx: &mut Canvas2d, offset_x: f64, offset_y: f64) {
        let se_v = se();
        let ce_v = ce();
        let r = self.r * self.draw_scale.clamp(0.04, 1.0);
        let (cx0, cy0) = self.center();
        let ox = cx0 - offset_x;
        let oy = cy0 - offset_y;
        let m = self.m;
        let rot_m = |p: [f64; 3]| -> [f64; 3] {
            [
                m[0] * p[0] + m[1] * p[1] + m[2] * p[2],
                m[3] * p[0] + m[4] * p[1] + m[5] * p[2],
                m[6] * p[0] + m[7] * p[1] + m[8] * p[2],
            ]
        };
        let proj = |v: [f64; 3]| -> (f64, f64, f64) {
            (
                ox + v[0] * r,
                oy + (v[2] * se_v - v[1] * ce_v) * r,
                v[2] * ce_v + v[1] * se_v,
            )
        };

        ctx.save();
        ctx.set_round_caps_joins();

        let sx = (self.x - offset_x) + r * 0.5 + self.y * 0.34;
        let sy = (self.z * se_v - offset_y) + r * 0.1 + self.y * 0.08;
        ctx.set_fill_style(Rgba::rgba(0, 0, 0, 0.03));
        for i in 0..6 {
            let q = r * (1.22 - i as f64 * 0.12);
            ctx.begin_path();
            ctx.ellipse(sx, sy, q, q * se_v, 0.0, TAU);
            ctx.fill();
        }

        match self.kind {
            ToyKind::Yarn => {
                let mut pts = Vec::with_capacity(self.tail.len() + 1);
                pts.push((self.x - offset_x, self.z * se_v - 2.0 - offset_y));
                for &(tx, tz) in &self.tail {
                    pts.push((tx - offset_x, tz * se_v - 1.5 - offset_y));
                }

                let emit_path = |c: &mut Canvas2d, list: &[(f64, f64)]| {
                    c.begin_path();
                    c.move_to(list[0].0, list[0].1);
                    for i in 1..(list.len() - 1) {
                        c.quadratic_curve_to(
                            list[i].0,
                            list[i].1,
                            (list[i].0 + list[i + 1].0) * 0.5,
                            (list[i].1 + list[i + 1].1) * 0.5,
                        );
                    }
                    let e = list[list.len() - 1];
                    c.line_to(e.0, e.1);
                };

                if let Some(sticker_col) = self.sticker_col {
                    emit_path(ctx, &pts);
                    ctx.set_stroke_style(sticker_col);
                    ctx.set_line_width(r * 0.135 + 5.0);
                    ctx.stroke();

                    ctx.begin_path();
                    ctx.arc(ox, oy, r + 3.4, 0.0, TAU);
                    ctx.set_fill_style(sticker_col);
                    ctx.fill();
                }

                emit_path(ctx, &pts);
                ctx.set_stroke_style(Rgba::from_hex(0xE9B53A));
                ctx.set_line_width(r * 0.135);
                ctx.stroke();

                ctx.begin_path();
                ctx.arc(ox, oy, r, 0.0, TAU);
                ctx.set_fill_style(Rgba::from_hex(0xE9B53A));
                ctx.fill();
                ctx.clip();

                ctx.set_stroke_style(Rgba::from_hex(0xB98717));
                ctx.set_line_width((r * 0.085).max(1.3));
                ctx.begin_path();
                for line in &self.strands {
                    let mut on = false;
                    for &p in line {
                        let v = rot_m(p);
                        let (px, py, vis) = proj(v);
                        if vis < 0.0 {
                            on = false;
                            continue;
                        }
                        if on {
                            ctx.line_to(px, py);
                        } else {
                            ctx.move_to(px, py);
                        }
                        on = true;
                    }
                }
                ctx.stroke();
            }
            ToyKind::TennisBall => {
                if let Some(sticker_col) = self.sticker_col {
                    ctx.begin_path();
                    ctx.arc(ox, oy, r + 3.4, 0.0, TAU);
                    ctx.set_fill_style(sticker_col);
                    ctx.fill();
                }
                ctx.begin_path();
                ctx.arc(ox, oy, r, 0.0, TAU);
                ctx.set_fill_style(Rgba::from_hex(0xC8E636));
                ctx.fill();
                ctx.save();
                ctx.clip();
                ctx.begin_path();
                ctx.arc(ox + r * 0.68, oy + r * 0.68, r * 1.0, 0.0, TAU);
                ctx.set_fill_style(Rgba::rgba(90, 120, 10, 0.18));
                ctx.fill();
                let a = 0.72_f64;
                let b = 0.28_f64;
                let ab2 = 2.0 * (a * b).sqrt();
                ctx.set_stroke_style(Rgba::from_hex(0xF8F8F2));
                ctx.set_line_width((r * 0.13).max(1.8));
                ctx.begin_path();
                let mut on = false;
                for i in 0..=96 {
                    let t_ang = (i as f64 / 96.0) * TAU;
                    let p = [
                        a * t_ang.cos() + b * (3.0 * t_ang).cos(),
                        a * t_ang.sin() - b * (3.0 * t_ang).sin(),
                        ab2 * (2.0 * t_ang).sin(),
                    ];
                    let v = rot_m(p);
                    let (px, py, vis) = proj(v);
                    if vis < -0.05 {
                        on = false;
                        continue;
                    }
                    if on {
                        ctx.line_to(px, py);
                    } else {
                        ctx.move_to(px, py);
                    }
                    on = true;
                }
                ctx.stroke();
                ctx.restore();
            }
            ToyKind::Apple => {
                let up = rot_m([0.0, 1.0, 0.0]);
                let (_ux, _uy, uvis) = proj(up);
                let tang = rot_m([0.55, 0.0, 0.25]);
                let (sx0, sy0, _) = proj([up[0] * 0.80, up[1] * 0.80, up[2] * 0.80]);
                let (sx1, sy1, _) = proj([up[0] * 1.32, up[1] * 1.32, up[2] * 1.32]);
                let (lx, ly, _) = proj([
                    up[0] * 1.24 + tang[0] * 0.56,
                    up[1] * 1.24 + tang[1] * 0.56,
                    up[2] * 1.24 + tang[2] * 0.56,
                ]);
                let lmx = (sx1 + lx) * 0.5;
                let lmy = (sy1 + ly) * 0.5;
                let ldx = lx - sx1;
                let ldy = ly - sy1;
                let llen = ldx.hypot(ldy).max(1e-6);
                let lnx = -ldy / llen * (llen * 0.44);
                let lny = ldx / llen * (llen * 0.44);

                let draw_apple_top = |c: &mut Canvas2d, outline: Option<Rgba>| {
                    let stem_w = (r * 0.14).max(2.0);
                    if let Some(sc) = outline {
                        c.set_stroke_style(sc);
                        c.set_fill_style(sc);
                        c.set_line_width(stem_w + 6.8);
                    } else {
                        c.set_stroke_style(Rgba::from_hex(0x6B4226));
                        c.set_line_width(stem_w);
                    }
                    c.begin_path();
                    c.move_to(sx0, sy0);
                    c.line_to(sx1, sy1);
                    c.stroke();

                    c.begin_path();
                    c.move_to(sx1, sy1);
                    c.quadratic_curve_to(lmx + lnx, lmy + lny, lx, ly);
                    c.quadratic_curve_to(lmx - lnx, lmy - lny, sx1, sy1);
                    c.close_path();
                    if outline.is_some() {
                        c.set_line_width(6.8);
                        c.fill();
                        c.stroke();
                    } else {
                        c.set_fill_style(Rgba::from_hex(0x5EBA38));
                        c.fill();
                    }
                };

                if let Some(sticker_col) = self.sticker_col {
                    if uvis > -0.35 {
                        draw_apple_top(ctx, Some(sticker_col));
                    }
                    ctx.begin_path();
                    ctx.arc(ox, oy, r + 3.4, 0.0, TAU);
                    ctx.set_fill_style(sticker_col);
                    ctx.fill();
                }
                if uvis > -0.25 && uvis <= 0.0 {
                    draw_apple_top(ctx, None);
                }
                ctx.begin_path();
                ctx.arc(ox, oy, r, 0.0, TAU);
                ctx.set_fill_style(Rgba::from_hex(0xDF3B35));
                ctx.fill();
                ctx.save();
                ctx.clip();
                ctx.set_stroke_style(Rgba::from_hex(0xBD2622));
                ctx.set_line_width((r * 0.07).max(1.1));
                ctx.begin_path();
                for k in 0..4 {
                    let ang = k as f64 * FRAC_PI_2;
                    let mut on = false;
                    for j in -12..=12 {
                        let lat = (j as f64 / 12.0) * PI * 0.48;
                        let p = [lat.cos() * ang.cos(), lat.sin(), lat.cos() * ang.sin()];
                        let v = rot_m(p);
                        let (px, py, vis) = proj(v);
                        if vis < 0.0 {
                            on = false;
                            continue;
                        }
                        if on {
                            ctx.line_to(px, py);
                        } else {
                            ctx.move_to(px, py);
                        }
                        on = true;
                    }
                }
                ctx.stroke();
                ctx.save();
                ctx.translate(ox - r * 0.34, oy - r * 0.34);
                ctx.rotate(-0.55);
                ctx.begin_path();
                ctx.ellipse(0.0, 0.0, r * 0.24, r * 0.13, 0.0, TAU);
                ctx.set_fill_style(Rgba::from_hex(0xFF9B96));
                ctx.fill();
                ctx.restore();
                ctx.restore();
                if uvis > 0.0 {
                    draw_apple_top(ctx, None);
                }
            }
            ToyKind::Acorn => {
                let up = rot_m([0.0, 1.0, 0.0]);
                let (ux, uy, uvis) = proj(up);
                let (sx0, sy0, _) = proj([up[0] * 0.90, up[1] * 0.90, up[2] * 0.90]);
                let (sx1, sy1, _) = proj([up[0] * 1.28, up[1] * 1.28, up[2] * 1.28]);
                let stem_w = (r * 0.18).max(2.4);
                if let Some(sticker_col) = self.sticker_col {
                    if uvis > -0.35 {
                        ctx.set_stroke_style(sticker_col);
                        ctx.set_line_width(stem_w + 6.8);
                        ctx.begin_path();
                        ctx.move_to(sx0, sy0);
                        ctx.line_to(sx1, sy1);
                        ctx.stroke();
                    }
                    ctx.begin_path();
                    ctx.arc(ox, oy, r + 3.4, 0.0, TAU);
                    ctx.set_fill_style(sticker_col);
                    ctx.fill();
                }
                if uvis > -0.35 && uvis <= 0.0 {
                    ctx.set_stroke_style(Rgba::from_hex(0x593112));
                    ctx.set_line_width(stem_w);
                    ctx.begin_path();
                    ctx.move_to(sx0, sy0);
                    ctx.line_to(sx1, sy1);
                    ctx.stroke();
                }
                ctx.begin_path();
                ctx.arc(ox, oy, r, 0.0, TAU);
                ctx.set_fill_style(Rgba::from_hex(0xC87E3B));
                ctx.fill();
                ctx.save();
                ctx.clip();
                const CAP_N: usize = 64;
                let y_lat = 0.20_f64;
                let q_lat = (1.0 - y_lat * y_lat).sqrt();
                let mut ring_pts = [(0.0_f64, 0.0_f64, 0.0_f64); CAP_N];
                let mut vis_cnt = 0usize;
                for (i, slot) in ring_pts.iter_mut().enumerate() {
                    let th = (i as f64 / CAP_N as f64) * TAU;
                    let v = rot_m([q_lat * th.cos(), y_lat, q_lat * th.sin()]);
                    *slot = proj(v);
                    if slot.2 >= 0.0 {
                        vis_cnt += 1;
                    }
                }
                ctx.set_fill_style(Rgba::from_hex(0x6B3D18));
                if vis_cnt == CAP_N {
                    ctx.begin_path();
                    for (i, &(px, py, _)) in ring_pts.iter().enumerate() {
                        if i == 0 {
                            ctx.move_to(px, py);
                        } else {
                            ctx.line_to(px, py);
                        }
                    }
                    ctx.close_path();
                    ctx.fill();
                } else if vis_cnt == 0 {
                    if uvis > 0.0 {
                        ctx.begin_path();
                        ctx.arc(ox, oy, r, 0.0, TAU);
                        ctx.fill();
                    }
                } else {
                    let mut start = 0usize;
                    for i in 0..CAP_N {
                        let prev = (i + CAP_N - 1) % CAP_N;
                        if ring_pts[i].2 >= 0.0 && ring_pts[prev].2 < 0.0 {
                            start = i;
                            break;
                        }
                    }
                    let mut vis_arc = Vec::with_capacity(CAP_N);
                    for k in 0..CAP_N {
                        let idx = (start + k) % CAP_N;
                        if ring_pts[idx].2 >= 0.0 {
                            vis_arc.push((ring_pts[idx].0, ring_pts[idx].1));
                        } else {
                            break;
                        }
                    }
                    if vis_arc.len() >= 2 {
                        let p_first = vis_arc[0];
                        let p_last = vis_arc[vis_arc.len() - 1];
                        let a_end = (p_last.1 - oy).atan2(p_last.0 - ox);
                        let a_start = (p_first.1 - oy).atan2(p_first.0 - ox);
                        let mut diff_ccw = (a_start - a_end).rem_euclid(TAU);
                        if diff_ccw < 1e-6 {
                            diff_ccw = TAU;
                        }
                        let diff_cw = diff_ccw - TAU;
                        let mid_ccw = a_end + diff_ccw * 0.5;
                        let mid_cw = a_end + diff_cw * 0.5;
                        let udx = ux - ox;
                        let udy = uy - oy;
                        let dot_ccw = mid_ccw.cos() * udx + mid_ccw.sin() * udy;
                        let dot_cw = mid_cw.cos() * udx + mid_cw.sin() * udy;
                        let sweep = if dot_ccw >= dot_cw { diff_ccw } else { diff_cw };
                        ctx.begin_path();
                        for (i, &(px, py)) in vis_arc.iter().enumerate() {
                            if i == 0 {
                                ctx.move_to(px, py);
                            } else {
                                ctx.line_to(px, py);
                            }
                        }
                        let segs = 16usize;
                        for s in 1..segs {
                            let ang = a_end + sweep * (s as f64 / segs as f64);
                            ctx.line_to(ox + ang.cos() * r * 1.05, oy + ang.sin() * r * 1.05);
                        }
                        ctx.close_path();
                        ctx.fill();
                    }
                }
                ctx.set_stroke_style(Rgba::from_hex(0x4C290D));
                ctx.set_line_width((r * 0.068).max(1.0));
                ctx.begin_path();
                for dir in [-1.0_f64, 1.0_f64] {
                    for k in 0..6 {
                        let base_th = k as f64 * (TAU / 6.0);
                        let mut on = false;
                        for j in 0..=10 {
                            let lat = mix(0.20, 0.94, j as f64 / 10.0);
                            let q = (1.0 - lat * lat).sqrt();
                            let th = base_th + dir * (lat - 0.20) * 1.4;
                            let v = rot_m([q * th.cos(), lat, q * th.sin()]);
                            let (px, py, vis) = proj(v);
                            if vis < 0.0 {
                                on = false;
                                continue;
                            }
                            if on {
                                ctx.line_to(px, py);
                            } else {
                                ctx.move_to(px, py);
                            }
                            on = true;
                        }
                    }
                }
                ctx.stroke();
                ctx.restore();
                if uvis > 0.0 {
                    ctx.set_stroke_style(Rgba::from_hex(0x593112));
                    ctx.set_line_width(stem_w);
                    ctx.begin_path();
                    ctx.move_to(sx0, sy0);
                    ctx.line_to(sx1, sy1);
                    ctx.stroke();
                }
            }
            ToyKind::SoccerBall => {
                // Classic 3D rotating truncated-icosahedron soccer ball (12 black pentagons + 30 hexagon seams)!
                if let Some(sticker_col) = self.sticker_col {
                    ctx.begin_path();
                    ctx.arc(ox, oy, r + 3.4, 0.0, TAU);
                    ctx.set_fill_style(sticker_col);
                    ctx.fill();
                }

                // Clean white leather base sphere
                ctx.begin_path();
                ctx.arc(ox, oy, r, 0.0, TAU);
                ctx.set_fill_style(Rgba::from_hex(0xF7F8FA));
                ctx.fill();

                ctx.save();
                ctx.clip();

                // Soft lower-right spherical shading for crisp 3D volume
                ctx.begin_path();
                ctx.arc(ox + r * 0.24, oy + r * 0.28, r * 0.98, 0.0, TAU);
                ctx.set_fill_style(Rgba::rgba(192, 200, 214, 0.26));
                ctx.fill();

                // 12 unit icosahedron vertices = centers of the 12 black pentagons
                let phi = 0.5 * (1.0 + 5.0_f64.sqrt());
                let inv = 1.0 / (1.0 + phi * phi).sqrt();
                let a = inv;
                let b = phi * inv;
                let verts: [[f64; 3]; 12] = [
                    [0.0, a, b],
                    [0.0, -a, b],
                    [0.0, a, -b],
                    [0.0, -a, -b],
                    [a, b, 0.0],
                    [-a, b, 0.0],
                    [a, -b, 0.0],
                    [-a, -b, 0.0],
                    [b, 0.0, a],
                    [-b, 0.0, a],
                    [b, 0.0, -a],
                    [-b, 0.0, -a],
                ];
                let norm3 = |v: [f64; 3]| -> [f64; 3] {
                    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
                    [v[0] / l, v[1] / l, v[2] / l]
                };
                let dot3 = |u: [f64; 3], v: [f64; 3]| -> f64 {
                    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
                };
                let cross3 = |u: [f64; 3], v: [f64; 3]| -> [f64; 3] {
                    [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ]
                };
                let limb_proj = |v: [f64; 3]| -> (f64, f64, f64) {
                    let (px, py, vis) = proj(v);
                    if vis >= 0.0 {
                        (px, py, vis)
                    } else {
                        let dx = px - ox;
                        let dy = py - oy;
                        let d = dx.hypot(dy).max(1e-6);
                        (ox + dx / d * r * 1.04, oy + dy / d * r * 1.04, vis)
                    }
                };

                // 30 hexagon-to-hexagon panel seam lines connecting adjacent pentagon corners
                ctx.set_stroke_style(Rgba::from_hex(0xAAB3C2));
                ctx.set_line_width((r * 0.055).max(0.95));
                ctx.begin_path();
                for i in 0..12 {
                    for j in (i + 1)..12 {
                        if dot3(verts[i], verts[j]) > 0.40 {
                            let p0 = norm3([
                                verts[i][0] * 0.66 + verts[j][0] * 0.34,
                                verts[i][1] * 0.66 + verts[j][1] * 0.34,
                                verts[i][2] * 0.66 + verts[j][2] * 0.34,
                            ]);
                            let p1 = norm3([
                                verts[j][0] * 0.66 + verts[i][0] * 0.34,
                                verts[j][1] * 0.66 + verts[i][1] * 0.34,
                                verts[j][2] * 0.66 + verts[i][2] * 0.34,
                            ]);
                            let mut on = false;
                            for s in 0..=6 {
                                let t = s as f64 / 6.0;
                                let pt = norm3([
                                    mix(p0[0], p1[0], t),
                                    mix(p0[1], p1[1], t),
                                    mix(p0[2], p1[2], t),
                                ]);
                                let (px, py, vis) = proj(rot_m(pt));
                                if vis < -0.02 {
                                    on = false;
                                    continue;
                                }
                                if on {
                                    ctx.line_to(px, py);
                                } else {
                                    ctx.move_to(px, py);
                                }
                                on = true;
                            }
                        }
                    }
                }
                ctx.stroke();

                // 12 black pentagon patches (sorted cyclically around each vertex & smoothly wrapped at the limb!)
                ctx.set_fill_style(Rgba::from_hex(0x232730));
                for i in 0..12 {
                    let c = verts[i];
                    let rc = rot_m(c);
                    let (_, _, cvis) = proj(rc);
                    if cvis < -0.34 {
                        continue;
                    }
                    // Gather 5 nearest icosahedron neighbors and sort cyclically around center `c`
                    let ref_axis = if c[1].abs() < 0.9 {
                        [0.0, 1.0, 0.0]
                    } else {
                        [1.0, 0.0, 0.0]
                    };
                    let t1 = norm3(cross3(ref_axis, c));
                    let t2 = cross3(c, t1);
                    let mut nbrs: Vec<(f64, [f64; 3])> = Vec::with_capacity(5);
                    for j in 0..12 {
                        if i != j && dot3(c, verts[j]) > 0.40 {
                            let corner = norm3([
                                c[0] * 0.66 + verts[j][0] * 0.34,
                                c[1] * 0.66 + verts[j][1] * 0.34,
                                c[2] * 0.66 + verts[j][2] * 0.34,
                            ]);
                            let diff = [
                                corner[0] - c[0],
                                corner[1] - c[1],
                                corner[2] - c[2],
                            ];
                            let ang = dot3(diff, t2).atan2(dot3(diff, t1));
                            nbrs.push((ang, corner));
                        }
                    }
                    nbrs.sort_by(|x, y| {
                        x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    if nbrs.len() < 5 {
                        continue;
                    }
                    let mut poly: Vec<(f64, f64)> = Vec::with_capacity(20);
                    let mut any_vis = false;
                    for k in 0..5 {
                        let p0 = nbrs[k].1;
                        let p1 = nbrs[(k + 1) % 5].1;
                        for s in 0..4 {
                            let t = s as f64 / 4.0;
                            let pt = norm3([
                                mix(p0[0], p1[0], t),
                                mix(p0[1], p1[1], t),
                                mix(p0[2], p1[2], t),
                            ]);
                            let (px, py, vis) = limb_proj(rot_m(pt));
                            if vis > 0.0 {
                                any_vis = true;
                            }
                            poly.push((px, py));
                        }
                    }
                    if any_vis && poly.len() >= 3 {
                        ctx.begin_path();
                        for (idx, &(px, py)) in poly.iter().enumerate() {
                            if idx == 0 {
                                ctx.move_to(px, py);
                            } else {
                                ctx.line_to(px, py);
                            }
                        }
                        ctx.close_path();
                        ctx.fill();
                    }
                }

                // Subtle glossy top-left highlight & crisp outer seam rim
                ctx.save();
                ctx.translate(ox - r * 0.32, oy - r * 0.32);
                ctx.rotate(-0.55);
                ctx.begin_path();
                ctx.ellipse(0.0, 0.0, r * 0.24, r * 0.13, 0.0, TAU);
                ctx.set_fill_style(Rgba::rgba(255, 255, 255, 0.55));
                ctx.fill();
                ctx.restore();

                ctx.restore();

                // Crisp subtle perimeter stroke so white panels stay distinct against bright backgrounds
                ctx.begin_path();
                ctx.arc(ox, oy, r - 0.5, 0.0, TAU);
                ctx.set_stroke_style(Rgba::from_hex(0x9BA4B4));
                ctx.set_line_width(1.1);
                ctx.stroke();
            }
            ToyKind::StarCandy => {
                // 3D Konpeito / 별사탕 (`#DCCA93`): 12 icosahedron sugar-crystal spikes tumbling in true 3D!
                let phi = (1.0 + 5.0_f64.sqrt()) * 0.5;
                let inv_l = 1.0 / (1.0 + phi * phi).sqrt();
                let a = inv_l;
                let b = phi * inv_l;
                let raw_dirs: [[f64; 3]; 12] = [
                    [0.0, a, b],
                    [0.0, -a, b],
                    [0.0, a, -b],
                    [0.0, -a, -b],
                    [a, b, 0.0],
                    [-a, b, 0.0],
                    [a, -b, 0.0],
                    [-a, -b, 0.0],
                    [b, 0.0, a],
                    [-b, 0.0, a],
                    [b, 0.0, -a],
                    [-b, 0.0, -a],
                ];

                struct CandyBump {
                    bx: f64,
                    by: f64,
                    tx: f64,
                    ty: f64,
                    vis: f64,
                    lit: f64,
                }
                let light = [-0.42_f64, 0.62, 0.66];
                let core_r = r * 0.72;
                let base_r = r * 0.42;
                let tip_r = r * 0.21;

                let mut bumps: Vec<CandyBump> = Vec::with_capacity(12);
                for &d0 in &raw_dirs {
                    let v = rot_m(d0);
                    let (bx, by, _) = proj([v[0] * 0.42, v[1] * 0.42, v[2] * 0.42]);
                    let (tx, ty, vis) = proj([v[0] * 0.87, v[1] * 0.87, v[2] * 0.87]);
                    let lit = (v[0] * light[0] + v[1] * light[1] + v[2] * light[2]).clamp(-1.0, 1.0);
                    bumps.push(CandyBump {
                        bx,
                        by,
                        tx,
                        ty,
                        vis,
                        lit,
                    });
                }

                // Helper to draw a smooth rounded sugar-spike capsule/cone from `(bx,by,rb)` to `(tx,ty,rt)`
                let trace_spike = |ctx: &mut Canvas2d,
                                   bx: f64,
                                   by: f64,
                                   rb: f64,
                                   tx: f64,
                                   ty: f64,
                                   rt: f64| {
                    let dx = tx - bx;
                    let dy = ty - by;
                    let dist = dx.hypot(dy);
                    if dist <= (rb - rt).abs() + 0.35 {
                        let rad = rb.max(rt);
                        let cx = if rb >= rt { bx } else { tx };
                        let cy = if rb >= rt { by } else { ty };
                        ctx.begin_path();
                        ctx.arc(cx, cy, rad, 0.0, TAU);
                        return;
                    }
                    let ang = dy.atan2(dx);
                    let cos_t = ((rb - rt) / dist).clamp(-0.98, 0.98);
                    let spread = cos_t.acos();
                    ctx.begin_path();
                    ctx.arc(bx, by, rb, ang + spread, ang + TAU - spread);
                    ctx.arc(tx, ty, rt, ang - spread, ang + spread);
                    ctx.close_path();
                };

                // 1) Custom star-shaped sticker outline wrapping every protruding sugar spike in 3D!
                if let Some(sticker_col) = self.sticker_col {
                    let pad = 3.1;
                    ctx.set_fill_style(sticker_col);
                    ctx.begin_path();
                    ctx.arc(ox, oy, core_r + pad, 0.0, TAU);
                    ctx.fill();
                    for bm in &bumps {
                        trace_spike(ctx, bm.bx, bm.by, base_r + pad, bm.tx, bm.ty, tip_r + pad);
                        ctx.fill();
                    }
                }

                // 2) Painter-sort all 12 spikes + central core back-to-front by exact 3D depth `vis`
                //    `idx = 12` represents the central sugar core (`depth = 0.0`)
                let mut order: Vec<(f64, usize)> = Vec::with_capacity(13);
                for (i, bm) in bumps.iter().enumerate() {
                    order.push((bm.vis, i));
                }
                order.push((0.0, 12));
                order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

                // Exact `#DCCA93` = RGB(220, 202, 147) shaded across warm honey-butter tones
                let shade_candy = |lit: f64| -> Rgba {
                    let t = (lit * 0.5 + 0.5).clamp(0.0, 1.0);
                    let (cr, cg, cb) = if t < 0.52 {
                        let k = t / 0.52;
                        (
                            176.0 + (220.0 - 176.0) * k,
                            154.0 + (202.0 - 154.0) * k,
                            96.0 + (147.0 - 96.0) * k,
                        )
                    } else {
                        let k = (t - 0.52) / 0.48;
                        (
                            220.0 + (244.0 - 220.0) * k,
                            202.0 + (234.0 - 202.0) * k,
                            147.0 + (196.0 - 147.0) * k,
                        )
                    };
                    Rgba::rgb(cr.round() as u8, cg.round() as u8, cb.round() as u8)
                };

                for &(_, idx) in &order {
                    if idx == 12 {
                        // Central core sphere (`#DCCA93` base + warm ambient shadow & top-left highlight)
                        ctx.begin_path();
                        ctx.arc(ox, oy, core_r, 0.0, TAU);
                        ctx.set_fill_style(Rgba::from_hex(0xDCCA93));
                        ctx.fill();
                        ctx.save();
                        ctx.clip();
                        ctx.begin_path();
                        ctx.arc(ox + core_r * 0.28, oy + core_r * 0.30, core_r * 0.92, 0.0, TAU);
                        ctx.set_fill_style(Rgba::rgba(148, 126, 72, 0.24));
                        ctx.fill();
                        ctx.begin_path();
                        ctx.arc(ox - core_r * 0.30, oy - core_r * 0.30, core_r * 0.58, 0.0, TAU);
                        ctx.set_fill_style(Rgba::rgba(255, 250, 232, 0.36));
                        ctx.fill();
                        ctx.restore();
                    } else {
                        let bm = &bumps[idx];
                        let fill_c = shade_candy(bm.lit);
                        trace_spike(ctx, bm.bx, bm.by, base_r, bm.tx, bm.ty, tip_r);
                        ctx.set_fill_style(fill_c);
                        ctx.fill();

                        // Crisp subtle warm sugar-ridge contour so overlapping bumps read cleanly
                        let edge_alpha = if bm.vis > -0.10 { 0.42 } else { 0.26 };
                        ctx.set_stroke_style(Rgba::rgba(136, 114, 62, edge_alpha));
                        ctx.set_line_width((r * 0.042).max(0.85));
                        ctx.stroke();

                        // Frosted sugar-crystal highlight dot near the tip of front-lit bumps
                        if bm.vis > -0.15 && bm.lit > -0.15 {
                            let h_a = ((bm.lit + 0.15) * 0.62).clamp(0.14, 0.68) as f32;
                            let hx = bm.tx - tip_r * 0.22;
                            let hy = bm.ty - tip_r * 0.22;
                            ctx.begin_path();
                            ctx.arc(hx, hy, (tip_r * 0.52).max(1.0), 0.0, TAU);
                            ctx.set_fill_style(Rgba::rgba(255, 253, 242, h_a));
                            ctx.fill();
                        }
                    }
                }
            }
        }
        ctx.restore();
    }
}

pub fn resolve_toy_collisions(toys: &mut [YarnBall], held_idx: Option<usize>) -> f64 {
    let mut max_impact = 0.0_f64;
    let n = toys.len();
    for i in 0..n {
        for j in (i + 1)..n {
            if toys[i].fall_hole.is_some() || toys[j].fall_hole.is_some() {
                continue;
            }
            let dy = (toys[i].y - toys[j].y).abs();
            let min_d = toys[i].r + toys[j].r;
            if dy > min_d {
                continue;
            }
            let dx = toys[j].x - toys[i].x;
            let dz = toys[j].z - toys[i].z;
            let d = dx.hypot(dz);
            if d >= min_d {
                continue;
            }
            let (nx, nz) = if d > 1e-6 {
                (dx / d, dz / d)
            } else {
                (1.0, 0.0)
            };
            let overlap = min_d - d;
            let i_held = held_idx == Some(i);
            let j_held = held_idx == Some(j);
            if i_held && !j_held {
                toys[j].x += nx * overlap;
                toys[j].z += nz * overlap;
            } else if j_held && !i_held {
                toys[i].x -= nx * overlap;
                toys[i].z -= nz * overlap;
            } else {
                toys[i].x -= nx * overlap * 0.5;
                toys[i].z -= nz * overlap * 0.5;
                toys[j].x += nx * overlap * 0.5;
                toys[j].z += nz * overlap * 0.5;
            }
            let rvx = toys[j].vx - toys[i].vx;
            let rvz = toys[j].vz - toys[i].vz;
            let vn = rvx * nx + rvz * nz;
            if vn < 0.0 {
                let impact = -vn;
                max_impact = max_impact.max(impact);
                let e = if toys[i].kind == ToyKind::TennisBall || toys[j].kind == ToyKind::TennisBall
                {
                    0.90
                } else {
                    0.82
                };
                let impulse = -(1.0 + e) * vn;
                let hop = if impact > 260.0 {
                    (impact * 0.16).min(130.0)
                } else {
                    0.0
                };
                if i_held && !j_held {
                    toys[j].push(nx * impulse, nz * impulse, hop);
                } else if j_held && !i_held {
                    toys[i].push(-nx * impulse, -nz * impulse, hop);
                } else {
                    toys[i].push(-nx * impulse * 0.5, -nz * impulse * 0.5, hop * 0.7);
                    toys[j].push(nx * impulse * 0.5, nz * impulse * 0.5, hop * 0.7);
                }
            }
        }
    }
    max_impact
}

#[inline]
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
