use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

#[derive(Clone, Copy, Debug)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

#[derive(Clone)]
struct State {
    transform: Transform,
    global_alpha: f32,
    fill_style: Rgba,
    stroke_style: Rgba,
    line_width: f32,
    line_cap: LineCap,
    line_join: LineJoin,
    clip_mask: Option<Rc<Mask>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            transform: Transform::identity(),
            global_alpha: 1.0,
            fill_style: Rgba::rgb(0, 0, 0),
            stroke_style: Rgba::rgb(0, 0, 0),
            line_width: 1.0,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            clip_mask: None,
        }
    }
}

/// HTML5 Canvas 2D compatible vector renderer backed by `tiny_skia::Pixmap`.
pub struct Canvas2d {
    pub pixmap: Pixmap,
    state: State,
    stack: Vec<State>,
    cmds: Vec<PathCmd>,
    has_point: bool,
}

impl Canvas2d {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            pixmap: Pixmap::new(w, h).expect("valid pixmap size"),
            state: State::default(),
            stack: Vec::with_capacity(8),
            cmds: Vec::with_capacity(256),
            has_point: false,
        }
    }

    pub fn ensure_size(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.pixmap.width() != w || self.pixmap.height() != h {
            self.pixmap = Pixmap::new(w, h).expect("valid pixmap size");
        }
    }

    pub fn clear(&mut self) {
        self.pixmap.data_mut().fill(0);
        self.stack.clear();
        self.state = State::default();
        self.cmds.clear();
        self.has_point = false;
    }

    #[allow(dead_code)]
    #[inline]
    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    #[allow(dead_code)]
    #[inline]
    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    pub fn save(&mut self) {
        self.stack.push(self.state.clone());
    }

    pub fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.state = s;
        }
    }

    pub fn translate(&mut self, x: f64, y: f64) {
        self.state.transform = self.state.transform.pre_translate(x as f32, y as f32);
    }

    pub fn scale(&mut self, sx: f64, sy: f64) {
        self.state.transform = self.state.transform.pre_scale(sx as f32, sy as f32);
    }

    pub fn rotate(&mut self, angle_rad: f64) {
        let deg = (angle_rad * 180.0 / PI) as f32;
        self.state.transform = self.state.transform.pre_rotate(deg);
    }

    /// Equivalent to HTML5 `ctx.transform(a, b, c, d, e, f)` where:
    /// `x' = a*x + c*y + e`, `y' = b*x + d*y + f`.
    pub fn transform(&mut self, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) {
        let t = Transform::from_row(a as f32, b as f32, c as f32, d as f32, e as f32, f as f32);
        self.state.transform = self.state.transform.pre_concat(t);
    }

    /// Equivalent to `hypot(m.a, m.b)` on `ctx.getTransform()`.
    pub fn transform_scale(&self) -> f64 {
        let t = self.state.transform;
        let s = (t.sx as f64).hypot(t.ky as f64);
        if s > 1e-6 { s } else { 1.0 }
    }

    #[inline]
    pub fn global_alpha(&self) -> f64 {
        self.state.global_alpha as f64
    }

    #[inline]
    pub fn set_global_alpha(&mut self, a: f64) {
        self.state.global_alpha = a.clamp(0.0, 1.0) as f32;
    }

    #[inline]
    pub fn set_fill_style(&mut self, c: Rgba) {
        self.state.fill_style = c;
    }

    #[inline]
    pub fn set_stroke_style(&mut self, c: Rgba) {
        self.state.stroke_style = c;
    }

    #[inline]
    pub fn set_line_width(&mut self, w: f64) {
        self.state.line_width = w.max(0.05) as f32;
    }

    #[inline]
    pub fn set_round_caps_joins(&mut self) {
        self.state.line_cap = LineCap::Round;
        self.state.line_join = LineJoin::Round;
    }

    pub fn begin_path(&mut self) {
        self.cmds.clear();
        self.has_point = false;
    }

    pub fn move_to(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        self.cmds.push(PathCmd::MoveTo(x as f32, y as f32));
        self.has_point = true;
    }

    pub fn line_to(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if !self.has_point {
            self.cmds.push(PathCmd::MoveTo(x as f32, y as f32));
            self.has_point = true;
        } else {
            self.cmds.push(PathCmd::LineTo(x as f32, y as f32));
        }
    }

    pub fn quadratic_curve_to(&mut self, cpx: f64, cpy: f64, x: f64, y: f64) {
        if !cpx.is_finite() || !cpy.is_finite() || !x.is_finite() || !y.is_finite() {
            return;
        }
        if !self.has_point {
            self.cmds.push(PathCmd::MoveTo(cpx as f32, cpy as f32));
            self.has_point = true;
        }
        self.cmds
            .push(PathCmd::QuadTo(cpx as f32, cpy as f32, x as f32, y as f32));
    }

    pub fn bezier_curve_to(
        &mut self,
        cp1x: f64,
        cp1y: f64,
        cp2x: f64,
        cp2y: f64,
        x: f64,
        y: f64,
    ) {
        if !cp1x.is_finite()
            || !cp1y.is_finite()
            || !cp2x.is_finite()
            || !cp2y.is_finite()
            || !x.is_finite()
            || !y.is_finite()
        {
            return;
        }
        if !self.has_point {
            self.cmds.push(PathCmd::MoveTo(cp1x as f32, cp1y as f32));
            self.has_point = true;
        }
        self.cmds.push(PathCmd::CubicTo(
            cp1x as f32,
            cp1y as f32,
            cp2x as f32,
            cp2y as f32,
            x as f32,
            y as f32,
        ));
    }

    pub fn close_path(&mut self) {
        if self.has_point {
            self.cmds.push(PathCmd::Close);
        }
    }

    /// Appends a circular arc `[start_angle .. end_angle]` (clockwise in Y-down Canvas coords)
    /// using exact cubic Bezier segments (`<= PI/2` per segment).
    pub fn arc(&mut self, cx: f64, cy: f64, r: f64, start_angle: f64, end_angle: f64) {
        self.ellipse(cx, cy, r, r, start_angle, end_angle);
    }

    /// Appends an axis-aligned ellipse arc `[start_angle .. end_angle]`.
    pub fn ellipse(
        &mut self,
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
        start_angle: f64,
        end_angle: f64,
    ) {
        if rx <= 0.0 || ry <= 0.0 || !cx.is_finite() || !cy.is_finite() {
            return;
        }
        let mut sweep = end_angle - start_angle;
        if sweep >= TAU {
            sweep = TAU;
        } else if sweep <= -TAU {
            sweep = -TAU;
        }
        let x0 = cx + rx * start_angle.cos();
        let y0 = cy + ry * start_angle.sin();
        if !self.has_point {
            self.move_to(x0, y0);
        } else {
            self.line_to(x0, y0);
        }
        if sweep.abs() < 1e-6 {
            return;
        }
        let segs = ((sweep.abs() / FRAC_PI_2).ceil() as usize).max(1);
        let step = sweep / (segs as f64);
        let k = (4.0 / 3.0) * (step / 4.0).tan();
        let mut a0 = start_angle;
        for _ in 0..segs {
            let a1 = a0 + step;
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let p0x = cx + rx * c0;
            let p0y = cy + ry * s0;
            let p3x = cx + rx * c1;
            let p3y = cy + ry * s1;
            let p1x = p0x - k * rx * s0;
            let p1y = p0y + k * ry * c0;
            let p2x = p3x + k * rx * s1;
            let p2y = p3y - k * ry * c1;
            self.bezier_curve_to(p1x, p1y, p2x, p2y, p3x, p3y);
            a0 = a1;
        }
    }

    fn build_path(&self) -> Option<Path> {
        if self.cmds.is_empty() {
            return None;
        }
        let mut pb = PathBuilder::with_capacity(self.cmds.len(), self.cmds.len() * 2);
        for &cmd in &self.cmds {
            match cmd {
                PathCmd::MoveTo(x, y) => pb.move_to(x, y),
                PathCmd::LineTo(x, y) => pb.line_to(x, y),
                PathCmd::QuadTo(cx, cy, x, y) => pb.quad_to(cx, cy, x, y),
                PathCmd::CubicTo(x1, y1, x2, y2, x, y) => pb.cubic_to(x1, y1, x2, y2, x, y),
                PathCmd::Close => pb.close(),
            }
        }
        pb.finish()
    }

    fn make_paint(c: Rgba, global_alpha: f32) -> Option<Paint<'static>> {
        let a = (c.a * global_alpha).clamp(0.0, 1.0);
        if a <= 0.0005 {
            return None;
        }
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.set_color(Color::from_rgba(
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            a,
        )?);
        Some(paint)
    }

    pub fn fill(&mut self) {
        let Some(paint) = Self::make_paint(self.state.fill_style, self.state.global_alpha) else {
            return;
        };
        let Some(path) = self.build_path() else {
            return;
        };
        self.pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            self.state.transform,
            self.state.clip_mask.as_deref(),
        );
    }

    pub fn stroke(&mut self) {
        let Some(paint) = Self::make_paint(self.state.stroke_style, self.state.global_alpha)
        else {
            return;
        };
        let Some(path) = self.build_path() else {
            return;
        };
        let stroke = Stroke {
            width: self.state.line_width,
            line_cap: self.state.line_cap,
            line_join: self.state.line_join,
            miter_limit: 10.0,
            dash: None,
        };
        self.pixmap.stroke_path(
            &path,
            &paint,
            &stroke,
            self.state.transform,
            self.state.clip_mask.as_deref(),
        );
    }

    pub fn clip(&mut self) {
        let Some(path) = self.build_path() else {
            return;
        };
        let w = self.pixmap.width();
        let h = self.pixmap.height();
        match &mut self.state.clip_mask {
            Some(mask) => {
                Rc::make_mut(mask).intersect_path(
                    &path,
                    FillRule::Winding,
                    true,
                    self.state.transform,
                );
            }
            None => {
                if let Some(mut mask) = Mask::new(w, h) {
                    mask.fill_path(&path, FillRule::Winding, true, self.state.transform);
                    self.state.clip_mask = Some(Rc::new(mask));
                }
            }
        }
    }

    /// Writes premultiplied BGRA8 pixels into `dst` (sized `width * height * 4`),
    /// ready for Win32 `UpdateLayeredWindow` (`AC_SRC_ALPHA`).
    pub fn copy_premultiplied_bgra_into(&self, dst: &mut [u8]) {
        let src = self.pixmap.data();
        debug_assert_eq!(src.len(), dst.len());
        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            d[0] = s[2]; // B
            d[1] = s[1]; // G
            d[2] = s[0]; // R
            d[3] = s[3]; // A
        }
    }

    /// Returns the current 2D affine transform `[sx, ky, kx, sy, tx, ty]` mapping local `(x, y)`
    /// to pixel coordinates `(sx*x + kx*y + tx, ky*x + sy*y + ty)`.
    #[inline]
    pub fn current_transform(&self) -> [f64; 6] {
        let t = self.state.transform;
        [
            t.sx as f64,
            t.ky as f64,
            t.kx as f64,
            t.sy as f64,
            t.tx as f64,
            t.ty as f64,
        ]
    }

    /// Returns whether the active `clip_mask` (if any) has non-zero coverage at pixel `(px, py)`.
    #[inline]
    pub fn clip_alpha_at(&self, px: usize, py: usize) -> u8 {
        let w = self.pixmap.width() as usize;
        let h = self.pixmap.height() as usize;
        if px >= w || py >= h {
            return 0;
        }
        match &self.state.clip_mask {
            Some(mask) => mask.data()[py * w + px],
            None => 255,
        }
    }

    /// Composites a straight-alpha RGBA8 buffer `(bw * bh * 4)` onto `self.pixmap` at `(px0, py0)`,
    /// respecting the active `clip_mask` and `global_alpha` using premultiplied source-over blending.
    pub fn composite_rgba_rect(
        &mut self,
        px0: usize,
        py0: usize,
        bw: usize,
        bh: usize,
        rgba: &[u8],
    ) {
        let pw = self.pixmap.width() as usize;
        let ph = self.pixmap.height() as usize;
        if bw == 0 || bh == 0 || px0 >= pw || py0 >= ph {
            return;
        }
        let max_w = bw.min(pw - px0);
        let max_h = bh.min(ph - py0);
        let ga = self.state.global_alpha.clamp(0.0, 1.0);
        if ga <= 0.0005 {
            return;
        }
        let mask_data = self.state.clip_mask.as_ref().map(|m| m.data());
        let dst_all = self.pixmap.data_mut();
        for ly in 0..max_h {
            let py = py0 + ly;
            let row_src = ly * bw * 4;
            let row_dst = (py * pw + px0) * 4;
            let row_mask = py * pw + px0;
            for lx in 0..max_w {
                let si = row_src + lx * 4;
                let sa_u8 = rgba[si + 3];
                if sa_u8 == 0 {
                    continue;
                }
                let ma_u8 = match mask_data {
                    Some(m) => m[row_mask + lx],
                    None => 255,
                };
                if ma_u8 == 0 {
                    continue;
                }
                let a = (sa_u8 as f32 / 255.0) * (ma_u8 as f32 / 255.0) * ga;
                let inv = 1.0 - a;
                let sr = rgba[si] as f32 * a;
                let sg = rgba[si + 1] as f32 * a;
                let sb = rgba[si + 2] as f32 * a;
                let sa = 255.0 * a;
                let di = row_dst + lx * 4;
                dst_all[di] = (sr + dst_all[di] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                dst_all[di + 1] =
                    (sg + dst_all[di + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                dst_all[di + 2] =
                    (sb + dst_all[di + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                dst_all[di + 3] =
                    (sa + dst_all[di + 3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    /// Copies raw premultiplied RGBA8 pixels from `[px0..px0+bw, py0..py0+bh]` into `out`.
    pub fn copy_rect_rgba(
        &self,
        px0: usize,
        py0: usize,
        bw: usize,
        bh: usize,
        out: &mut Vec<u8>,
    ) {
        let pw = self.pixmap.width() as usize;
        let ph = self.pixmap.height() as usize;
        out.resize(bw * bh * 4, 0);
        if bw == 0 || bh == 0 || px0 >= pw || py0 >= ph {
            return;
        }
        let max_w = bw.min(pw - px0);
        let max_h = bh.min(ph - py0);
        let src = self.pixmap.data();
        for ly in 0..max_h {
            let s_off = ((py0 + ly) * pw + px0) * 4;
            let d_off = ly * bw * 4;
            out[d_off..d_off + max_w * 4].copy_from_slice(&src[s_off..s_off + max_w * 4]);
        }
    }

    /// Restores previously saved premultiplied RGBA8 pixels from `saved` over `[px0..px0+bw, py0..py0+bh]`
    /// weighted by per-pixel coverage `mask_u8` (`0` = keep current, `255` = full saved pixel).
    pub fn blend_saved_rect_with_mask(
        &mut self,
        px0: usize,
        py0: usize,
        bw: usize,
        bh: usize,
        saved: &[u8],
        mask_u8: &[u8],
    ) {
        let pw = self.pixmap.width() as usize;
        let ph = self.pixmap.height() as usize;
        if bw == 0 || bh == 0 || px0 >= pw || py0 >= ph {
            return;
        }
        let max_w = bw.min(pw - px0);
        let max_h = bh.min(ph - py0);
        let dst = self.pixmap.data_mut();
        for ly in 0..max_h {
            let d_row = ((py0 + ly) * pw + px0) * 4;
            let s_row = ly * bw * 4;
            let m_row = ly * bw;
            for lx in 0..max_w {
                let m = mask_u8[m_row + lx];
                if m == 0 {
                    continue;
                }
                let di = d_row + lx * 4;
                let si = s_row + lx * 4;
                if m == 255 {
                    dst[di..di + 4].copy_from_slice(&saved[si..si + 4]);
                } else {
                    let t = m as u32;
                    let inv = 255 - t;
                    for c in 0..4 {
                        dst[di + c] =
                            ((saved[si + c] as u32 * t + dst[di + c] as u32 * inv + 127) / 255)
                                as u8;
                    }
                }
            }
        }
    }
}
