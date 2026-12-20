//! Vector drawing primitives and icons (tiny-skia).
use crate::library::Palette;
use tiny_skia::*;

pub fn paint(rgb: [f32; 3], a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(
        Color::from_rgba(rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0), a.clamp(0.0, 1.0))
            .unwrap(),
    );
    p.anti_alias = true;
    p
}

pub fn rr_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let c = r * 0.5523;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + c, y, x + w, y + r - c, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + c, x + w - r + c, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - c, y + h, x, y + h - r + c, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - c, x + r - c, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn fill_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: [f32; 3], a: f32) {
    if a <= 0.002 || w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(p) = rr_path(x, y, w, h, r) {
        pix.fill_path(&p, &paint(rgb, a), FillRule::Winding, Transform::identity(), None);
    }
}

pub fn stroke_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, rgb: [f32; 3], a: f32) {
    if a <= 0.002 {
        return;
    }
    if let Some(p) = rr_path(x, y, w, h, r) {
        let s = Stroke { width, ..Stroke::default() };
        pix.stroke_path(&p, &paint(rgb, a), &s, Transform::identity(), None);
    }
}

pub fn fill_circle(pix: &mut Pixmap, cx: f32, cy: f32, r: f32, rgb: [f32; 3], a: f32) {
    if a <= 0.002 || r <= 0.0 {
        return;
    }
    if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
        pix.fill_path(&p, &paint(rgb, a), FillRule::Winding, Transform::identity(), None);
    }
}

/// Draws an image clipped to a rounded rect, scaled to (w,h).
pub fn draw_art(pix: &mut Pixmap, art: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, alpha: f32) {
    if alpha <= 0.002 || w <= 0.5 || h <= 0.5 {
        return;
    }
    let sx = w / art.width() as f32;
    let sy = h / art.height() as f32;
    let mut p = Paint::default();
    p.anti_alias = true;
    p.shader = Pattern::new(
        art.as_ref(),
        SpreadMode::Pad,
        FilterQuality::Bilinear,
        alpha.clamp(0.0, 1.0),
        Transform::from_row(sx, 0.0, 0.0, sy, x, y),
    );
    if let Some(path) = rr_path(x, y, w, h, r) {
        pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn gradient_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c0: [f32; 3], c1: [f32; 3], a: f32) {
    if a <= 0.002 {
        return;
    }
    let col = |c: [f32; 3]| Color::from_rgba(c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0).unwrap();
    let mut p = Paint::default();
    p.anti_alias = true;
    if let Some(sh) = LinearGradient::new(
        Point::from_xy(x, y),
        Point::from_xy(x + w, y + h),
        vec![GradientStop::new(0.0, col(c0)), GradientStop::new(1.0, col(c1))],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        p.shader = sh;
        if a < 0.999 {
            p.shader.apply_opacity(a);
        }
        if let Some(path) = rr_path(x, y, w, h, r) {
            pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }
}

pub fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = (h.rem_euclid(360.0)) / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

fn radial(pix: &mut Pixmap, cx: f32, cy: f32, r: f32, rgb: [f32; 3], a: f32) {
    let col = |al: f32| Color::from_rgba(rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0), al).unwrap();
    if let Some(sh) = RadialGradient::new(
        Point::from_xy(cx, cy),
        Point::from_xy(cx, cy),
        r,
        vec![GradientStop::new(0.0, col(a)), GradientStop::new(0.55, col(a * 0.45)), GradientStop::new(1.0, col(0.0))],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let mut p = Paint::default();
        p.shader = sh;
        let (w, h) = (pix.width() as f32, pix.height() as f32);
        pix.fill_rect(Rect::from_xywh(0.0, 0.0, w, h).unwrap(), &p, Transform::identity(), None);
    }
}

/// 1px lit edge: bright toward the top-left, a faint line toward the bottom-right.
pub fn rim_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, a: f32) {
    if a <= 0.002 {
        return;
    }
    let col = |al: f32| Color::from_rgba(1.0, 1.0, 1.0, al.clamp(0.0, 1.0)).unwrap();
    if let Some(sh) = LinearGradient::new(
        Point::from_xy(x, y),
        Point::from_xy(x + w * 0.55, y + h.max(w * 0.25)),
        vec![GradientStop::new(0.0, col(0.46 * a)), GradientStop::new(0.4, col(0.13 * a)), GradientStop::new(1.0, col(0.10 * a))],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let mut p = Paint::default();
        p.anti_alias = true;
        p.shader = sh;
        if let Some(path) = rr_path(x + width * 0.5, y + width * 0.5, w - width, h - width, (r - width * 0.5).max(0.0)) {
            let st = Stroke { width, ..Stroke::default() };
            pix.stroke_path(&path, &p, &st, Transform::identity(), None);
        }
    }
}

/// Soft round glow confined to its own bounding box (cheap enough to use behind artwork).
pub fn glow(pix: &mut Pixmap, cx: f32, cy: f32, r: f32, rgb: [f32; 3], a: f32) {
    if a <= 0.003 || r <= 1.0 {
        return;
    }
    let col = |al: f32| Color::from_rgba(rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0), al.clamp(0.0, 1.0)).unwrap();
    if let Some(sh) = RadialGradient::new(
        Point::from_xy(cx, cy),
        Point::from_xy(cx, cy),
        r,
        vec![GradientStop::new(0.0, col(a)), GradientStop::new(0.5, col(a * 0.4)), GradientStop::new(1.0, col(0.0))],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let mut p = Paint::default();
        p.shader = sh;
        if let Some(rc) = Rect::from_xywh(cx - r, cy - r, 2.0 * r, 2.0 * r) {
            pix.fill_rect(rc, &p, Transform::identity(), None);
        }
    }
}

/// Soft vertical gradient fill with per-stop alpha.
pub fn vgrad_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, top: ([f32; 3], f32), bot: ([f32; 3], f32)) {
    let col = |c: ([f32; 3], f32)| Color::from_rgba(c.0[0].clamp(0.0, 1.0), c.0[1].clamp(0.0, 1.0), c.0[2].clamp(0.0, 1.0), c.1.clamp(0.0, 1.0)).unwrap();
    if let Some(sh) = LinearGradient::new(
        Point::from_xy(x, y),
        Point::from_xy(x, y + h),
        vec![GradientStop::new(0.0, col(top)), GradientStop::new(1.0, col(bot))],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let mut p = Paint::default();
        p.anti_alias = true;
        p.shader = sh;
        if let Some(path) = rr_path(x, y, w, h, r) {
            pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }
}

/// Diagonal two-colour gradient with per-stop alpha.
pub fn dgrad_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c0: ([f32; 3], f32), c1: ([f32; 3], f32)) {
    let col = |c: ([f32; 3], f32)| Color::from_rgba(c.0[0].clamp(0.0, 1.0), c.0[1].clamp(0.0, 1.0), c.0[2].clamp(0.0, 1.0), c.1.clamp(0.0, 1.0)).unwrap();
    if let Some(sh) = LinearGradient::new(
        Point::from_xy(x, y),
        Point::from_xy(x + w, y + h),
        vec![GradientStop::new(0.0, col(c0)), GradientStop::new(1.0, col(c1))],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let mut p = Paint::default();
        p.anti_alias = true;
        p.shader = sh;
        if let Some(path) = rr_path(x, y, w, h, r) {
            pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }
}

/// Smooth drop shadow: many thin layers whose coverage adds up to a soft falloff (no visible bands).
pub fn soft_shadow(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, blur: f32, dy: f32, a: f32) {
    if a <= 0.002 || blur <= 0.5 {
        return;
    }
    let n = 18;
    for i in 0..n {
        let t = i as f32 / (n - 1) as f32; // 0 = outermost
        let g = blur * (1.0 - t).powf(1.5);
        let q = a * 0.085 * (0.55 + 0.45 * t);
        fill_rr(pix, x - g, y + dy - g, w + 2.0 * g, h + 2.0 * g, r + g, [0.0, 0.0, 0.0], q);
    }
}

/// Deterministic generated cover: deep ground, three soft colour fields, a faint sheen.
pub fn gen_art(seed: u32, size: u32) -> (Pixmap, Palette) {
    let mut pix = Pixmap::new(size, size).unwrap();
    let s = size as f32;
    let hs = seed.wrapping_mul(2654435761);
    let h0 = ((hs >> 8) % 360) as f32;
    let (c0, c1, c2) = (hsv(h0, 0.72, 0.98), hsv(h0 + 52.0, 0.66, 0.92), hsv(h0 + 168.0, 0.55, 1.0));
    gradient_rr(&mut pix, 0.0, 0.0, s, s, 0.0, hsv(h0 + 8.0, 0.55, 0.22), hsv(h0 + 40.0, 0.60, 0.07), 1.0);
    let f = |k: u32| ((hs >> k) & 0xff) as f32 / 255.0;
    radial(&mut pix, s * (0.15 + 0.35 * f(0)), s * (0.70 + 0.25 * f(5)), s * 0.78, c0, 0.95);
    radial(&mut pix, s * (0.55 + 0.35 * f(11)), s * (0.15 + 0.35 * f(3)), s * 0.62, c1, 0.80);
    radial(&mut pix, s * (0.40 + 0.40 * f(17)), s * (0.40 + 0.30 * f(9)), s * 0.50, c2, 0.40);
    dgrad_rr(&mut pix, 0.0, 0.0, s, s, 0.0, ([1.0, 1.0, 1.0], 0.20), ([1.0, 1.0, 1.0], 0.0));
    vgrad_rr(&mut pix, 0.0, s * 0.55, s, s * 0.45, 0.0, ([0.0, 0.0, 0.0], 0.0), ([0.0, 0.0, 0.0], 0.38));
    (pix, [c0, c1, c2])
}

/// Spinning arc used for "connecting" states.
pub fn spinner(pix: &mut Pixmap, cx: f32, cy: f32, r: f32, t: f32, rgb: [f32; 3], a: f32) {
    if a <= 0.003 {
        return;
    }
    let head = t * 5.2;
    let len = 1.0 + 3.6 * (0.5 + 0.5 * (t * 2.1).sin());
    let steps = 28;
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let ang = head - len * (1.0 - i as f32 / steps as f32);
        let (px, py) = (cx + r * ang.cos(), cy + r * ang.sin());
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    if let Some(p) = pb.finish() {
        let st = Stroke { width: (r * 0.24).max(1.6), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        pix.stroke_path(&p, &paint(rgb, a), &st, Transform::identity(), None);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Search,
    Home,
    Library,
    Volume,
    ChevronDown,
    ChevronUp,
    Plus,
    Shuffle,
    Repeat,
    Stream,
    Close,
    Note,
    Download,
    Refresh,
    Sliders,
    User,
    Check,
}

pub fn icon(pix: &mut Pixmap, kind: Icon, cx: f32, cy: f32, s: f32, rgb: [f32; 3], a: f32) {
    if a <= 0.003 {
        return;
    }
    let fill = paint(rgb, a);
    let st = |w: f32| Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    let id = Transform::identity();
    let tri = |pb: &mut PathBuilder, ax: f32, ay: f32, bx: f32, by: f32, ccx: f32, ccy: f32| {
        pb.move_to(ax, ay);
        pb.line_to(bx, by);
        pb.line_to(ccx, ccy);
        pb.close();
    };
    match kind {
        Icon::Play | Icon::Next | Icon::Prev => {
            let dir = if kind == Icon::Prev { -1.0 } else { 1.0 };
            let mut pb = PathBuilder::new();
            let off = if kind == Icon::Play { 0.04 } else { -0.10 } * dir;
            tri(
                &mut pb,
                cx + s * (off - 0.30 * dir),
                cy - s * 0.38,
                cx + s * (off - 0.30 * dir),
                cy + s * 0.38,
                cx + s * (off + 0.42 * dir),
                cy,
            );
            if let Some(p) = pb.finish() {
                pix.fill_path(&p, &fill, FillRule::Winding, id, None);
                pix.stroke_path(&p, &fill, &st(s * 0.14), id, None);
            }
            if kind != Icon::Play {
                fill_rr(pix, cx + dir * s * 0.38 - s * 0.07, cy - s * 0.40, s * 0.14, s * 0.80, s * 0.05, rgb, a);
            }
        }
        Icon::Pause => {
            fill_rr(pix, cx - s * 0.30, cy - s * 0.36, s * 0.22, s * 0.72, s * 0.07, rgb, a);
            fill_rr(pix, cx + s * 0.08, cy - s * 0.36, s * 0.22, s * 0.72, s * 0.07, rgb, a);
        }
        Icon::Search => {
            if let Some(p) = PathBuilder::from_circle(cx - s * 0.07, cy - s * 0.07, s * 0.30) {
                pix.stroke_path(&p, &fill, &st(s * 0.11), id, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx + s * 0.16, cy + s * 0.16);
            pb.line_to(cx + s * 0.38, cy + s * 0.38);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.12), id, None);
            }
        }
        Icon::Sliders => {
            for (j, (yy, kx)) in [(-0.28f32, -0.12f32), (0.0, 0.16), (0.28, -0.18)].iter().enumerate() {
                let _ = j;
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.40, cy + s * yy);
                pb.line_to(cx + s * 0.40, cy + s * yy);
                if let Some(p) = pb.finish() {
                    pix.stroke_path(&p, &fill, &st(s * 0.09), id, None);
                }
                fill_circle(pix, cx + s * kx, cy + s * yy, s * 0.13, rgb, a);
            }
        }
        Icon::User => {
            fill_circle(pix, cx, cy - s * 0.14, s * 0.19, rgb, a);
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.36, cy + s * 0.38);
            pb.cubic_to(cx - s * 0.36, cy + s * 0.06, cx + s * 0.36, cy + s * 0.06, cx + s * 0.36, cy + s * 0.38);
            pb.close();
            if let Some(p) = pb.finish() {
                pix.fill_path(&p, &fill, FillRule::Winding, id, None);
            }
        }
        Icon::Check => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.32, cy + s * 0.02);
            pb.line_to(cx - s * 0.08, cy + s * 0.26);
            pb.line_to(cx + s * 0.34, cy - s * 0.22);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.15), id, None);
            }
        }
        Icon::Home => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.40, cy - s * 0.02);
            pb.line_to(cx, cy - s * 0.38);
            pb.line_to(cx + s * 0.40, cy - s * 0.02);
            pb.move_to(cx - s * 0.30, cy - s * 0.10);
            pb.line_to(cx - s * 0.30, cy + s * 0.36);
            pb.line_to(cx + s * 0.30, cy + s * 0.36);
            pb.line_to(cx + s * 0.30, cy - s * 0.10);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.11), id, None);
            }
        }
        Icon::Library => {
            fill_rr(pix, cx - s * 0.36, cy - s * 0.34, s * 0.14, s * 0.68, s * 0.05, rgb, a);
            fill_rr(pix, cx - s * 0.14, cy - s * 0.34, s * 0.14, s * 0.68, s * 0.05, rgb, a);
            let mut pb = PathBuilder::new();
            pb.move_to(cx + s * 0.16, cy - s * 0.32);
            pb.line_to(cx + s * 0.36, cy + s * 0.30);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.14), id, None);
            }
        }
        Icon::Volume => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.40, cy - s * 0.14);
            pb.line_to(cx - s * 0.22, cy - s * 0.14);
            pb.line_to(cx - s * 0.02, cy - s * 0.32);
            pb.line_to(cx - s * 0.02, cy + s * 0.32);
            pb.line_to(cx - s * 0.22, cy + s * 0.14);
            pb.line_to(cx - s * 0.40, cy + s * 0.14);
            pb.close();
            if let Some(p) = pb.finish() {
                pix.fill_path(&p, &fill, FillRule::Winding, id, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx + s * 0.14, cy - s * 0.17);
            pb.quad_to(cx + s * 0.30, cy, cx + s * 0.14, cy + s * 0.17);
            pb.move_to(cx + s * 0.26, cy - s * 0.30);
            pb.quad_to(cx + s * 0.56, cy, cx + s * 0.26, cy + s * 0.30);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.09), id, None);
            }
        }
        Icon::ChevronDown | Icon::ChevronUp => {
            let d = if kind == Icon::ChevronDown { 1.0 } else { -1.0 };
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.32, cy - s * 0.12 * d);
            pb.line_to(cx, cy + s * 0.14 * d);
            pb.line_to(cx + s * 0.32, cy - s * 0.12 * d);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.13), id, None);
            }
        }
        Icon::Shuffle => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.40, cy - s * 0.20);
            pb.line_to(cx - s * 0.16, cy - s * 0.20);
            pb.cubic_to(cx + s * 0.02, cy - s * 0.20, cx - s * 0.02, cy + s * 0.20, cx + s * 0.16, cy + s * 0.20);
            pb.line_to(cx + s * 0.34, cy + s * 0.20);
            pb.move_to(cx - s * 0.40, cy + s * 0.20);
            pb.line_to(cx - s * 0.16, cy + s * 0.20);
            pb.cubic_to(cx - s * 0.06, cy + s * 0.20, cx - s * 0.06, cy + s * 0.20, cx - s * 0.02, cy + s * 0.12);
            pb.move_to(cx + s * 0.04, cy - s * 0.12);
            pb.cubic_to(cx + s * 0.08, cy - s * 0.20, cx + s * 0.08, cy - s * 0.20, cx + s * 0.16, cy - s * 0.20);
            pb.line_to(cx + s * 0.34, cy - s * 0.20);
            pb.move_to(cx + s * 0.24, cy - s * 0.30);
            pb.line_to(cx + s * 0.35, cy - s * 0.20);
            pb.line_to(cx + s * 0.24, cy - s * 0.10);
            pb.move_to(cx + s * 0.24, cy + s * 0.10);
            pb.line_to(cx + s * 0.35, cy + s * 0.20);
            pb.line_to(cx + s * 0.24, cy + s * 0.30);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.10), id, None);
            }
        }
        Icon::Repeat => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.36, cy + s * 0.02);
            pb.cubic_to(cx - s * 0.36, cy - s * 0.12, cx - s * 0.30, cy - s * 0.20, cx - s * 0.16, cy - s * 0.20);
            pb.line_to(cx + s * 0.32, cy - s * 0.20);
            pb.move_to(cx + s * 0.22, cy - s * 0.30);
            pb.line_to(cx + s * 0.33, cy - s * 0.20);
            pb.line_to(cx + s * 0.22, cy - s * 0.10);
            pb.move_to(cx + s * 0.36, cy - s * 0.02);
            pb.cubic_to(cx + s * 0.36, cy + s * 0.12, cx + s * 0.30, cy + s * 0.20, cx + s * 0.16, cy + s * 0.20);
            pb.line_to(cx - s * 0.32, cy + s * 0.20);
            pb.move_to(cx - s * 0.22, cy + s * 0.10);
            pb.line_to(cx - s * 0.33, cy + s * 0.20);
            pb.line_to(cx - s * 0.22, cy + s * 0.30);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.10), id, None);
            }
        }
        Icon::Stream => {
            if let Some(p) = rr_path(cx - s * 0.42, cy - s * 0.30, s * 0.84, s * 0.60, s * 0.16) {
                pix.stroke_path(&p, &fill, &st(s * 0.10), id, None);
            }
            let mut pb = PathBuilder::new();
            tri(&mut pb, cx - s * 0.08, cy - s * 0.13, cx - s * 0.08, cy + s * 0.13, cx + s * 0.15, cy);
            if let Some(p) = pb.finish() {
                pix.fill_path(&p, &fill, FillRule::Winding, id, None);
                pix.stroke_path(&p, &fill, &st(s * 0.05), id, None);
            }
        }
        Icon::Close => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.24, cy - s * 0.24);
            pb.line_to(cx + s * 0.24, cy + s * 0.24);
            pb.move_to(cx + s * 0.24, cy - s * 0.24);
            pb.line_to(cx - s * 0.24, cy + s * 0.24);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.11), id, None);
            }
        }
        Icon::Note => {
            fill_circle(pix, cx - s * 0.14, cy + s * 0.22, s * 0.17, rgb, a);
            fill_rr(pix, cx - s * 0.0, cy - s * 0.32, s * 0.075, s * 0.56, s * 0.03, rgb, a);
            let mut pb = PathBuilder::new();
            pb.move_to(cx + s * 0.07, cy - s * 0.32);
            pb.cubic_to(cx + s * 0.07, cy - s * 0.12, cx + s * 0.32, cy - s * 0.16, cx + s * 0.30, cy + s * 0.04);
            pb.cubic_to(cx + s * 0.24, cy - s * 0.10, cx + s * 0.14, cy - s * 0.12, cx + s * 0.07, cy - s * 0.12);
            pb.close();
            if let Some(p) = pb.finish() {
                pix.fill_path(&p, &fill, FillRule::Winding, id, None);
            }
        }
        Icon::Download => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - s * 0.34);
            pb.line_to(cx, cy + s * 0.16);
            pb.move_to(cx - s * 0.22, cy - s * 0.06);
            pb.line_to(cx, cy + s * 0.18);
            pb.line_to(cx + s * 0.22, cy - s * 0.06);
            pb.move_to(cx - s * 0.32, cy + s * 0.34);
            pb.line_to(cx + s * 0.32, cy + s * 0.34);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.11), id, None);
            }
        }
        Icon::Refresh => {
            let mut pb = PathBuilder::new();
            let steps = 22;
            for i in 0..=steps {
                let ang = -0.3 + 5.0 * i as f32 / steps as f32;
                let (px, py) = (cx + s * 0.30 * ang.cos(), cy + s * 0.30 * ang.sin());
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            let (ex, ey) = (cx + s * 0.30 * (4.7f32).cos(), cy + s * 0.30 * (4.7f32).sin());
            pb.move_to(ex + s * 0.02, ey - s * 0.16);
            pb.line_to(ex, ey);
            pb.line_to(ex + s * 0.17, ey + s * 0.04);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.10), id, None);
            }
        }
        Icon::Plus => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.30, cy);
            pb.line_to(cx + s * 0.30, cy);
            pb.move_to(cx, cy - s * 0.30);
            pb.line_to(cx, cy + s * 0.30);
            if let Some(p) = pb.finish() {
                pix.stroke_path(&p, &fill, &st(s * 0.13), id, None);
            }
        }
    }
}
