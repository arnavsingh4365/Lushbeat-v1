//! Frame composition, ambient background, sidebar, player (mini bar <-> full screen) and toasts.
use super::*;
use crate::glass;
use rayon::prelude::*;

impl App {
    // ───────────────────────── frame ─────────────────────────

    fn pal_delta(&self) -> f32 {
        let mut d = 0.0f32;
        for i in 0..3 {
            for c in 0..3 {
                d = d.max((self.pal[i][c] - self.cv.bg_pal[i][c]).abs());
            }
        }
        d
    }

    pub fn render(&mut self) {
        self.hits.clear();
        self.post.clear();
        self.pglass.clear();
        self.sliders.clear();
        self.vsliders.clear();
        let prof = std::env::var_os("LUSHBEAT_PROF").is_some();
        let t_0 = std::time::Instant::now();

        let np = self.np.x.clamp(0.0, 1.0);
        let k = self.k;
        let (w, h) = (self.w as f32, self.h as f32);
        let mini = [258.0 * k, h - 98.0 * k, w - 272.0 * k, 84.0 * k];
        let full = [14.0 * k, 14.0 * k, w - 28.0 * k, h - 28.0 * k];
        let e = self.np.x;
        let rect = [
            lerp(mini[0], full[0], e),
            lerp(mini[1], full[1], e),
            lerp(mini[2], full[2], e),
            lerp(mini[3], full[3], e),
        ];

        // While the full-screen player is open nothing behind it moves, so the page + glass is drawn once and reused.
        let open = self.np.x > 0.999 && self.np.target > 0.5;
        if !open {
            self.cv.np_cache = None;
        }
        let stale = self.pal_delta() > 0.004 && self.time - self.cv.np_t > 0.25;
        let cached = open && self.cv.np_cache.as_ref().map_or(false, |c| c.len() == self.cv.frame.data().len()) && !stale;
        let mut t_3 = t_0;
        if cached {
            let c = self.cv.np_cache.as_ref().unwrap();
            self.cv.frame.data_mut().copy_from_slice(c);
        } else {
            self.draw_bg();
            self.draw_page();
            self.cv.scene.data_mut().copy_from_slice(self.cv.frame.data());

            // sidebar glass: pre-rendered while the player is closed (nothing moves behind it)
            let sa = 1.0 - smoothstep(0.0, 0.55, np);
            if sa > 0.01 {
                let (sx, sy, sw, sh) = (14.0 * k, 14.0 * k, 228.0 * k, h - 28.0 * k);
                let mut g = self.glass_params(28.0 * k);
                if self.np.x < 0.001 {
                    let (x0, y0) = (sx.floor() as usize, sy.floor() as usize);
                    let (x1, y1) = (((sx + sw).ceil() as usize).min(self.w as usize), ((sy + sh).ceil() as usize).min(self.h as usize));
                    let stride = self.w as usize * 4;
                    if self.cv.side.is_none() {
                        glass::draw_fast(&mut self.cv.frame, &self.cv.scene, sx, sy, sw, sh, &g);
                        let data = self.cv.frame.data();
                        let mut buf = Vec::with_capacity((x1 - x0) * 4 * (y1 - y0));
                        for y in y0..y1 {
                            buf.extend_from_slice(&data[y * stride + x0 * 4..y * stride + x1 * 4]);
                        }
                        self.cv.side = Some(buf);
                    } else if let Some(buf) = self.cv.side.as_ref() {
                        let rw = (x1 - x0) * 4;
                        let data = self.cv.frame.data_mut();
                        for (i, y) in (y0..y1).enumerate() {
                            data[y * stride + x0 * 4..y * stride + x1 * 4].copy_from_slice(&buf[i * rw..(i + 1) * rw]);
                        }
                    }
                } else {
                    g.opacity = sa;
                    glass::draw_fast(&mut self.cv.frame, &self.cv.scene, sx, sy, sw, sh, &g);
                }
            }
            // morphing player panel (mini bar <-> full screen)
            let mut g = self.glass_params(lerp(30.0 * k, 42.0 * k, np));
            g.tint_a = lerp(0.50, 0.40, np);
            self.shadow(rect[0], rect[1], rect[2], rect[3], g.radius, 30.0 * k, 10.0 * k, 0.55 * (1.0 - np));
            glass::draw_fast(&mut self.cv.frame, &self.cv.scene, rect[0], rect[1], rect[2], rect[3], &g);
            t_3 = std::time::Instant::now();
            if open {
                self.cv.np_cache = Some(self.cv.frame.data().to_vec());
                self.cv.np_t = self.time;
            }
        }

        let sa = 1.0 - smoothstep(0.0, 0.55, np);
        if !cached {
            self.draw_sidebar(sa);
            let post = std::mem::take(&mut self.post);
            let pa = 1.0 - smoothstep(0.0, 0.5, np);
            if pa > 0.01 {
                for p in post {
                    match p {
                        Post::Text { s, x, y, px, bold, rgb, a, mw, ls } => {
                            self.txt_ls(&s, x, y, px, bold, rgb, a * pa, mw, ls);
                        }
                        Post::Icon { k, cx, cy, s, rgb, a } => icon(&mut self.cv.frame, k, cx, cy, s, rgb, a * pa),
                        Post::Rect { x, y, w, h, r, rgb, a } => fill_rr(&mut self.cv.frame, x, y, w, h, r, rgb, a * pa),
                    }
                }
            }
        }
        let t_4 = std::time::Instant::now();
        self.draw_player(mini, full, rect);
        self.draw_toast(mini);
        if prof {
            let t_5 = std::time::Instant::now();
            eprintln!("setup+page+glass {:.1} sidebar/post {:.1} player {:.1}", (t_3 - t_0).as_secs_f32() * 1e3, (t_4 - t_3).as_secs_f32() * 1e3, (t_5 - t_4).as_secs_f32() * 1e3);
        }
        self.hover = if self.drag.is_some() { self.hover } else { self.hit_at(self.mouse) };
    }

    /// The ambient background only changes slowly, so it is rendered into a cache a few times per second.
    fn draw_bg(&mut self) {
        let delta = self.pal_delta();
        let interval = if delta > 0.004 { 0.10 } else { 0.5 };
        if self.time - self.cv.bg_t >= interval || self.cv.bg.width() != self.w {
            self.refresh_bg();
            self.cv.bg_t = self.time;
            self.cv.bg_pal = self.pal;
            self.cv.side = None;
        }
        self.cv.frame.data_mut().copy_from_slice(self.cv.bg.data());
    }

    fn refresh_bg(&mut self) {
        let (sw, sh) = (self.cv.small.width() as f32, self.cv.small.height() as f32);
        let b = |v: f32| (v * 255.0) as u8;
        self.cv.small.fill(Color::from_rgba8(b(BASE[0]), b(BASE[1]), b(BASE[2]), 255));
        let t = self.time;
        let big = sw.max(sh);
        for i in 0..5usize {
            let f = i as f32;
            let cx = sw * (0.5 + 0.46 * (t * 0.10 + f * 1.9).sin() * (f * 0.7 + 1.0).cos());
            let cy = sh * (0.5 + 0.44 * (t * 0.08 + f * 2.7).cos());
            let c = self.pal[i % 3];
            let r = big * (0.50 + 0.07 * (t * 0.2 + f).sin());
            let al = if i == 0 { 0.46 } else { 0.34 };
            let col = |a: f32| Color::from_rgba((c[0] * 0.90).min(1.0), (c[1] * 0.90).min(1.0), (c[2] * 0.90).min(1.0), a).unwrap();
            if let Some(sh_) = RadialGradient::new(
                Point::from_xy(cx, cy),
                Point::from_xy(cx, cy),
                r,
                vec![GradientStop::new(0.0, col(al)), GradientStop::new(0.6, col(al * 0.35)), GradientStop::new(1.0, col(0.0))],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut p = Paint::default();
                p.shader = sh_;
                self.cv.small.fill_rect(Rect::from_xywh(0.0, 0.0, sw, sh).unwrap(), &p, Transform::identity(), None);
            }
        }
        // overhead light, then a gentle vignette (both at low resolution)
        glow(&mut self.cv.small, sw * 0.30, -sh * 0.10, sw * 0.62, WHITE, 0.055);
        if let Some(sh_) = LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(0.0, sh),
            vec![
                GradientStop::new(0.0, Color::from_rgba(0.0, 0.0, 0.0, 0.18).unwrap()),
                GradientStop::new(0.45, Color::from_rgba(0.0, 0.0, 0.0, 0.30).unwrap()),
                GradientStop::new(1.0, Color::from_rgba(0.0, 0.0, 0.0, 0.58).unwrap()),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut p = Paint::default();
            p.shader = sh_;
            self.cv.small.fill_rect(Rect::from_xywh(0.0, 0.0, sw, sh).unwrap(), &p, Transform::identity(), None);
        }
        let Canvas { small, bg, grain, .. } = &mut self.cv;
        upscale_grain(small, bg, grain);
    }

    /// Cached soft shadow: one pre-blurred sprite per (quantised) size, drawn scaled.
    pub(super) fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, blur: f32, dy: f32, a: f32) {
        if a <= 0.003 || w < 2.0 || h < 2.0 {
            return;
        }
        let q = |v: f32| ((v / 24.0).ceil().max(1.0) * 24.0) as u32;
        let (qw, qh) = (q(w), q(h));
        let qr = ((r / 4.0).round().max(1.0) * 4.0) as u32;
        let qb = ((blur / 6.0).round().max(1.0) * 6.0) as u32;
        let key = (qw, qh, qr, qb);
        if !self.cv.shadows.contains_key(&key) {
            if self.cv.shadows.len() > 40 {
                self.cv.shadows.clear();
            }
            let mut pm = Pixmap::new(qw + 2 * qb, qh + 2 * qb).unwrap();
            soft_shadow(&mut pm, qb as f32, qb as f32, qw as f32, qh as f32, qr as f32, qb as f32, 0.0, 1.0);
            self.cv.shadows.insert(key, pm);
        }
        let sprite = &self.cv.shadows[&key];
        let sx = (w + 2.0 * blur) / (qw + 2 * qb) as f32;
        let sy = (h + 2.0 * blur) / (qh + 2 * qb) as f32;
        let pp = PixmapPaint { opacity: a.clamp(0.0, 1.0), quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        self.cv.frame.draw_pixmap(0, 0, sprite.as_ref(), &pp, Transform::from_row(sx, 0.0, 0.0, sy, x - blur, y + dy - blur), None);
    }

    // ───────────────────────── covers ─────────────────────────

    /// Draws the cover for a library track (or a placeholder).
    pub(super) fn cover(&mut self, idx: Option<usize>, x: f32, y: f32, w: f32, h: f32, r: f32, a: f32, big: bool) {
        if let Some(i) = idx {
            if Some(i) == self.cur && self.ytrack.is_none() {
                if big {
                    if let Some(art) = &self.art_big {
                        draw_art(&mut self.cv.frame, art, x, y, w, h, r, a);
                        return;
                    }
                }
            }
            if let Some(Some(t)) = self.thumbs.get(i) {
                draw_art(&mut self.cv.frame, t, x, y, w, h, r, a);
                return;
            }
            let title = self.lib.get(i).map_or(String::new(), |t| t.title.clone());
            self.placeholder(&title, x, y, w, h, r, a);
        } else {
            self.placeholder("", x, y, w, h, r, a);
        }
    }

    /// Cover of a streamed track: the cached thumbnail, the now-playing art if it is the current one, or a placeholder.
    pub(super) fn cover_yt(&mut self, t: &YtTrack, x: f32, y: f32, w: f32, h: f32, r: f32, a: f32) {
        let is_cur = self.ytrack.as_ref().map_or(false, |c| c.id == t.id);
        if is_cur {
            if let Some(art) = &self.art_small {
                draw_art(&mut self.cv.frame, art, x, y, w, h, r, a);
                return;
            }
        }
        if let Some(px) = self.yt_thumbs.get(&t.id) {
            draw_art(&mut self.cv.frame, px, x, y, w, h, r, a);
            return;
        }
        self.placeholder(&t.title, x, y, w, h, r, a);
    }

    pub(super) fn placeholder(&mut self, seed: &str, x: f32, y: f32, w: f32, h: f32, r: f32, a: f32) {
        let hh = (seed_of(seed) % 360) as f32;
        gradient_rr(&mut self.cv.frame, x, y, w, h, r, hsv(hh, 0.45, 0.34), hsv(hh + 40.0, 0.55, 0.14), a);
        icon(&mut self.cv.frame, Icon::Note, x + w * 0.5, y + h * 0.5, w * 0.42, WHITE, 0.32 * a);
    }

    /// Current cover at any size: art if loaded, otherwise whichever placeholder fits.
    fn cover_now(&mut self, x: f32, y: f32, s: f32, r: f32, a: f32) {
        if let Some(t) = self.ytrack.clone() {
            if s > 140.0 * self.k {
                if let Some(art) = &self.art_big {
                    draw_art(&mut self.cv.frame, art, x, y, s, s, r, a);
                    return;
                }
            }
            self.cover_yt(&t, x, y, s, s, r, a);
        } else {
            let cur = self.cur;
            self.cover(cur, x, y, s, s, r, a, true);
        }
    }

    // ───────────────────────── sidebar ─────────────────────────

    fn draw_sidebar(&mut self, sa: f32) {
        if sa < 0.01 {
            return;
        }
        let k = self.k;
        let h = self.h as f32;
        let (sx, sy, sw, sh) = (14.0 * k, 14.0 * k, 228.0 * k, h - 28.0 * k);
        let on = self.np.x < 0.05;
        if on {
            self.hit(ID_BLOCK, sx, sy, sw, sh);
        }
        let acc = self.accent();

        // brand
        let (lx, ly, ls) = (sx + 26.0 * k, sy + 28.0 * k, 36.0 * k);
        dgrad_rr(&mut self.cv.frame, lx, ly, ls, ls, 11.0 * k, (lighten(self.pal[0], 0.15), sa), (self.pal[1], sa));
        stroke_rr(&mut self.cv.frame, lx + 0.5, ly + 0.5, ls - 1.0, ls - 1.0, 11.0 * k, 1.0 * k, WHITE, 0.28 * sa);
        for (j, bh) in [10.0f32, 19.0, 13.0].iter().enumerate() {
            let bh = bh * k;
            fill_rr(&mut self.cv.frame, lx + 9.5 * k + j as f32 * 7.5 * k, ly + ls * 0.5 - bh * 0.5, 4.0 * k, bh, 2.0 * k, WHITE, 0.96 * sa);
        }
        self.txt_ls("Lushbeat", sx + 72.0 * k, sy + 54.0 * k, 23.0 * k, true, WHITE, sa, None, -0.2 * k);

        // navigation
        let idx = match self.page {
            Page::Home => 0.0,
            Page::Search => 1.0,
            Page::Library => 2.0,
            Page::Stream => 3.0,
            Page::Settings => 3.0,
        };
        let pa = if self.page == Page::Settings { 0.0 } else { sa };
        self.pill.set(idx);
        let ih = 46.0 * k;
        let gap = 44.0 * k;
        let y0 = sy + 126.0 * k;
        let ypos = |i: f32| y0 + i * ih + (i - 2.0).clamp(0.0, 1.0) * gap;
        self.txt_ls("BROWSE", sx + 30.0 * k, y0 - 16.0 * k, 10.5 * k, true, WHITE, 0.34 * sa, None, 1.8 * k);
        self.txt_ls("STREAM", sx + 30.0 * k, ypos(3.0) - 16.0 * k, 10.5 * k, true, WHITE, 0.34 * sa, None, 1.8 * k);

        let py = ypos(self.pill.x);
        let (pxx, pww, phh) = (sx + 12.0 * k, sw - 24.0 * k, 42.0 * k);
        vgrad_rr(&mut self.cv.frame, pxx, py, pww, phh, 14.0 * k, (WHITE, 0.115 * pa), (WHITE, 0.060 * pa));
        stroke_rr(&mut self.cv.frame, pxx + 0.5, py + 0.5, pww - 1.0, phh - 1.0, 14.0 * k, 1.0 * k, WHITE, 0.10 * pa);
        fill_rr(&mut self.cv.frame, pxx + 7.0 * k, py + phh * 0.5 - 9.0 * k, 3.0 * k, 18.0 * k, 1.5 * k, acc, 0.95 * pa);

        let items = [
            (Icon::Home, "Home", Page::Home),
            (Icon::Search, "Search", Page::Search),
            (Icon::Library, "Library", Page::Library),
            (Icon::Stream, "YouTube Music", Page::Stream),
        ];
        for (i, (ic, name, pg)) in items.iter().enumerate() {
            let id = ID_NAV + i as u32;
            let hv = self.hov(id);
            let sel: f32 = if *pg == self.page { 1.0 } else { 0.0 };
            let a = lerp(0.58, 1.0, sel.max(hv * 0.85)) * sa;
            let top = ypos(i as f32);
            let cy = top + phh * 0.5;
            icon(&mut self.cv.frame, *ic, sx + 38.0 * k, cy, 21.0 * k, if sel > 0.5 { acc } else { WHITE }, a);
            self.txt_ls(name, sx + 64.0 * k, cy + 5.2 * k, 15.0 * k, true, WHITE, a, None, 0.0);
            if on {
                self.hit(id, pxx, top, pww, phh);
            }
        }

        // status + add folder
        if self.scanning {
            let n = self.scan_progress.load(Ordering::Relaxed);
            let pulse = 0.55 + 0.3 * (self.time * 4.0).sin();
            self.txt(&format!("Scanning…  {n}"), sx + 30.0 * k, sy + sh - 140.0 * k, 12.5 * k, false, acc, pulse * sa, None);
        }
        {
            let sel: f32 = if self.page == Page::Settings { 1.0 } else { 0.0 };
            let hv = self.hov(ID_SETTINGS);
            let (rx, ry, rw, rh) = (sx + 12.0 * k, sy + sh - 122.0 * k, sw - 24.0 * k, 42.0 * k);
            if sel > 0.5 {
                vgrad_rr(&mut self.cv.frame, rx, ry, rw, rh, 14.0 * k, (WHITE, 0.115 * sa), (WHITE, 0.060 * sa));
                fill_rr(&mut self.cv.frame, rx + 7.0 * k, ry + rh * 0.5 - 9.0 * k, 3.0 * k, 18.0 * k, 1.5 * k, acc, 0.95 * sa);
            }
            let a = lerp(0.58, 1.0, sel.max(hv * 0.85)) * sa;
            icon(&mut self.cv.frame, Icon::Sliders, sx + 38.0 * k, ry + rh * 0.5, 21.0 * k, if sel > 0.5 { acc } else { WHITE }, a);
            self.txt_ls("Settings", sx + 64.0 * k, ry + rh * 0.5 + 5.2 * k, 15.0 * k, true, WHITE, a, None, 0.0);
            if on {
                self.hit(ID_SETTINGS, rx, ry, rw, rh);
            }
        }
        let (bx, by, bw, bh) = (sx + 14.0 * k, sy + sh - 66.0 * k, sw - 28.0 * k, 46.0 * k);
        let hv = self.hov(ID_ADD);
        let pr = self.prs(ID_ADD);
        fill_rr(&mut self.cv.frame, bx, by + pr * 1.5 * k, bw, bh - pr * 3.0 * k, 15.0 * k, WHITE, (0.05 + 0.09 * hv) * sa);
        stroke_rr(&mut self.cv.frame, bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, 15.0 * k, 1.0 * k, WHITE, (0.10 + 0.08 * hv) * sa);
        icon(&mut self.cv.frame, Icon::Plus, bx + 28.0 * k, by + bh * 0.5, 17.0 * k, WHITE, (0.72 + 0.28 * hv) * sa);
        self.txt("Add folder", bx + 50.0 * k, by + bh * 0.5 + 5.0 * k, 14.5 * k, true, WHITE, (0.78 + 0.22 * hv) * sa, None);
        if on {
            self.hit(ID_ADD, bx, by, bw, bh);
        }
    }

    // ───────────────────────── controls ─────────────────────────

    pub(super) fn slider(&mut self, id: u32, x: f32, y: f32, w: f32, frac: f32, a: f32, active: bool) {
        let k = self.k;
        let hv = self.hov(id).max(if self.drag == Some(id) { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
        let th = lerp(3.5, 6.5, hv) * k;
        fill_rr(&mut self.cv.frame, x, y - th * 0.5, w, th, th * 0.5, WHITE, 0.16 * a);
        let fw = (w * frac.clamp(0.0, 1.0)).max(0.0);
        fill_rr(&mut self.cv.frame, x, y - th * 0.5, fw, th, th * 0.5, WHITE, 0.94 * a);
        if hv > 0.03 {
            fill_circle(&mut self.cv.frame, x + fw, y + 1.0 * k, 8.0 * k * hv, [0.0, 0.0, 0.0], 0.25 * hv * a);
            fill_circle(&mut self.cv.frame, x + fw, y, 7.0 * k * hv, WHITE, a);
        }
        self.sliders.insert(id, (x, w));
        if active {
            self.hit(id, x - 8.0 * k, y - 14.0 * k, w + 16.0 * k, 28.0 * k);
        }
    }

    pub(super) fn round_btn(&mut self, id: u32, cx: f32, cy: f32, r: f32, kind: Icon, isz: f32, a: f32, active: bool) {
        let hv = self.hov(id);
        let pr = self.prs(id);
        let sc = 1.0 + 0.08 * hv - 0.12 * pr;
        fill_circle(&mut self.cv.frame, cx, cy, r * sc, WHITE, (0.11 * hv + 0.09 * pr) * a);
        icon(&mut self.cv.frame, kind, cx, cy, isz * sc, WHITE, (0.86 + 0.14 * hv) * a);
        if active {
            self.hit(id, cx - r, cy - r, 2.0 * r, 2.0 * r);
        }
    }

    /// Shuffle / repeat style toggle: dimmed when off, accent coloured with a dot when on.
    fn toggle_btn(&mut self, id: u32, cx: f32, cy: f32, kind: Icon, on: bool, one: bool, isz: f32, a: f32, active: bool) {
        let k = self.k;
        let hv = self.hov(id);
        let pr = self.prs(id);
        let acc = self.accent();
        let sc = 1.0 + 0.08 * hv - 0.12 * pr;
        let col = if on { acc } else { WHITE };
        let al = if on { 1.0 } else { 0.50 + 0.30 * hv };
        icon(&mut self.cv.frame, kind, cx, cy, isz * sc, col, al * a);
        if on {
            fill_circle(&mut self.cv.frame, cx, cy + isz * 0.62, 1.8 * k, acc, a);
        }
        if one {
            let w = self.cv.fonts.measure("1", isz * 0.44, true);
            self.txt("1", cx - w * 0.5, cy + isz * 0.16, isz * 0.44, true, acc, a, None);
        }
        if active {
            self.hit(id, cx - isz * 0.8, cy - isz * 0.8, isz * 1.6, isz * 1.6);
        }
    }

    pub(super) fn play_btn(&mut self, cx: f32, cy: f32, r: f32, isz: f32, a: f32, active: bool) {
        let k = self.k;
        let hv = self.hov(ID_PLAY);
        let pr = self.prs(ID_PLAY);
        let sc = 1.0 + 0.06 * hv - 0.10 * pr;
        let acc = self.accent();
        let p = self.play_sp.x.clamp(0.0, 1.0);
        glow(&mut self.cv.frame, cx, cy + 2.0 * k, r * 2.1, acc, 0.22 * a * (0.4 + 0.6 * p));
        fill_circle(&mut self.cv.frame, cx, cy + 1.5 * k, r * sc * 1.02, [0.0, 0.0, 0.0], 0.28 * a);
        fill_circle(&mut self.cv.frame, cx, cy, r * sc, WHITE, (0.94 + 0.06 * hv) * a);
        if self.buffering() {
            spinner(&mut self.cv.frame, cx, cy, r * 0.42, self.time, INK, 0.9 * a);
        } else {
            icon(&mut self.cv.frame, Icon::Play, cx, cy, isz * sc * lerp(1.0, 0.6, p), INK, (1.0 - p) * a);
            icon(&mut self.cv.frame, Icon::Pause, cx, cy, isz * sc * lerp(0.6, 1.0, p), INK, p * a);
        }
        if active {
            self.hit(ID_PLAY, cx - r, cy - r, 2.0 * r, 2.0 * r);
        }
    }

    // ───────────────────────── player (mini bar <-> full screen) ─────────────────────────

    fn draw_player(&mut self, mini: [f32; 4], full: [f32; 4], rect: [f32; 4]) {
        let k = self.k;
        let np = self.np.x.clamp(0.0, 1.0);
        let am = 1.0 - smoothstep(0.0, 0.30, np);
        let an = smoothstep(0.62, 1.0, np);
        let mini_on = np < 0.05;
        let np_on = np > 0.95;
        let has = self.has_track();
        let tf = self.title_fade.x.clamp(0.0, 1.0);
        let (title, artist, album, stream) = match self.now() {
            Some(n) => (n.title, n.artist, n.album, n.stream),
            None => ("Nothing playing".to_string(), "Pick a song to start".to_string(), String::new(), false),
        };
        let _ = album;
        let buffering = self.buffering();
        let sub = if buffering { "Connecting…".to_string() } else { artist.clone() };
        let pos = if self.drag == Some(ID_SEEK) || self.drag == Some(ID_NPSEEK) { self.drag_frac * self.dur() } else { self.pos() };
        let dur = self.dur();
        let frac = if dur > 0.5 { pos / dur } else { 0.0 };
        let dy = rect[1] - mini[1];

        if mini_on {
            self.hit(ID_BLOCK, mini[0], mini[1], mini[2], mini[3]);
            self.hit(ID_EXPAND, mini[0], mini[1], mini[2] * 0.30, mini[3]);
        } else if np_on {
            self.hit(ID_BLOCK, full[0], full[1], full[2], full[3]);
        }

        // geometry of the full-screen layout
        let (fx, fy, fw, fh) = (full[0], full[1], full[2], full[3]);
        let wide = fw > 980.0 * k;
        let left_w = if wide { fw * 0.46 } else { fw };
        let asz = (left_w * 0.70).min(fh * 0.42).max(120.0 * k);
        let lcx = fx + left_w * 0.5;
        let art_top = fy + 86.0 * k;
        let sc = lerp(0.88, 1.0, self.art_sc.x.clamp(0.0, 1.2));
        let np_size = asz * sc;
        let np_x = lcx - np_size * 0.5;
        let np_y = art_top + (asz - np_size) * 0.5;
        let acc = self.accent();

        // ── shared cover (morphs between mini and full) ──
        if has {
            let (ax, ay, as_) = (
                lerp(mini[0] + 12.0 * k, np_x, self.np.x),
                lerp(mini[1] + 12.0 * k, np_y, self.np.x),
                lerp(60.0 * k, np_size, self.np.x),
            );
            if an > 0.01 {
                glow(&mut self.cv.frame, ax + as_ * 0.5, ay + as_ * 0.55, as_ * 0.78, self.pal[0], 0.30 * an);
                self.shadow(ax, ay, as_, as_, 24.0 * k, 46.0 * k, 22.0 * k, 0.70 * an);
            } else if am > 0.01 {
                self.shadow(ax, ay, as_, as_, 12.0 * k, 12.0 * k, 4.0 * k, 0.45 * am);
            }
            let rad = lerp(12.0 * k, 24.0 * k, np);
            self.cover_now(ax, ay, as_, rad, 1.0);
            stroke_rr(&mut self.cv.frame, ax + 0.5, ay + 0.5, as_ - 1.0, as_ - 1.0, rad, 1.0 * k, WHITE, 0.12);
        } else if am > 0.01 {
            fill_rr(&mut self.cv.frame, mini[0] + 12.0 * k, rect[1] + 12.0 * k, 60.0 * k, 60.0 * k, 12.0 * k, WHITE, 0.06 * am);
            icon(&mut self.cv.frame, Icon::Note, mini[0] + 42.0 * k, rect[1] + 42.0 * k, 26.0 * k, WHITE, 0.30 * am);
        }

        // ── mini bar content ──
        if am > 0.01 {
            let ty = mini[1] + dy;
            let tx = mini[0] + 86.0 * k;
            let mw = (mini[2] * 0.25).max(120.0 * k);
            self.txt(&title, tx, ty + 37.0 * k + (1.0 - tf) * 6.0 * k, 15.0 * k, true, WHITE, am * tf, Some(mw));
            let ioff = if stream && has { 17.0 * k } else { 0.0 };
            if ioff > 0.0 {
                icon(&mut self.cv.frame, Icon::Stream, tx + 6.5 * k, ty + 55.0 * k, 14.0 * k, acc, 0.85 * am * tf);
            }
            self.txt(&sub, tx + ioff, ty + 59.0 * k, 12.5 * k, false, WHITE, 0.58 * am * tf, Some(mw - ioff));
            let cx = mini[0] + mini[2] * 0.5;
            let cy = ty + 30.0 * k;
            let (sh_on, rep) = (self.shuffle, self.repeat);
            if mini[2] > 700.0 * k {
                self.toggle_btn(ID_SHUF, cx - 124.0 * k, cy, Icon::Shuffle, sh_on, false, 19.0 * k, am, mini_on);
                self.toggle_btn(ID_REP, cx + 124.0 * k, cy, Icon::Repeat, rep != Repeat::Off, rep == Repeat::One, 19.0 * k, am, mini_on);
            }
            self.round_btn(ID_PREV, cx - 64.0 * k, cy, 21.0 * k, Icon::Prev, 19.0 * k, am, mini_on);
            self.play_btn(cx, cy, 24.0 * k, 22.0 * k, am, mini_on);
            self.round_btn(ID_NEXT, cx + 64.0 * k, cy, 21.0 * k, Icon::Next, 19.0 * k, am, mini_on);
            let bw = (mini[2] * 0.34).min(420.0 * k);
            let by = ty + 66.0 * k;
            self.slider(ID_SEEK, cx - bw * 0.5, by, bw, frac, am, mini_on);
            let (t0, t1) = (fmt_time(pos), fmt_time(dur));
            let w0 = self.cv.fonts.measure(&t0, 11.0 * k, false);
            self.txt(&t0, cx - bw * 0.5 - w0 - 10.0 * k, by + 4.0 * k, 11.0 * k, false, WHITE, 0.5 * am, None);
            self.txt(&t1, cx + bw * 0.5 + 10.0 * k, by + 4.0 * k, 11.0 * k, false, WHITE, 0.5 * am, None);
            if mini[2] > 820.0 * k {
                let vx = mini[0] + mini[2] - 62.0 * k - 112.0 * k;
                icon(&mut self.cv.frame, Icon::Volume, vx - 20.0 * k, ty + 42.0 * k, 19.0 * k, WHITE, 0.62 * am);
                let v = if self.drag == Some(ID_VOL) { self.drag_frac } else { self.volume };
                self.slider(ID_VOL, vx, ty + 42.0 * k, 102.0 * k, v, am, mini_on);
            }
            self.round_btn(ID_EXPAND, mini[0] + mini[2] - 36.0 * k, ty + 42.0 * k, 17.0 * k, Icon::ChevronUp, 17.0 * k, am * 0.9, mini_on);
        }

        // ── full screen content ──
        if an > 0.01 {
            self.round_btn(ID_CLOSE, fx + 44.0 * k, fy + 46.0 * k, 20.0 * k, Icon::ChevronDown, 20.0 * k, an, np_on);
            self.txt_ls("NOW PLAYING", fx + 78.0 * k, fy + 50.5 * k, 11.5 * k, true, WHITE, 0.55 * an, None, 1.9 * k);
            // source chip
            {
                let label = if stream { "YOUTUBE MUSIC" } else { "YOUR LIBRARY" };
                let lw = self.cv.fonts.measure_ls(label, 10.0 * k, true, 1.5 * k);
                let ex = fx + 78.0 * k + self.cv.fonts.measure_ls("NOW PLAYING", 11.5 * k, true, 1.9 * k) + 16.0 * k;
                let (cw, ch) = (lw + 24.0 * k, 22.0 * k);
                fill_rr(&mut self.cv.frame, ex, fy + 35.0 * k, cw, ch, ch * 0.5, if stream { acc } else { WHITE }, if stream { 0.20 } else { 0.09 } * an);
                stroke_rr(&mut self.cv.frame, ex + 0.5, fy + 35.5 * k, cw - 1.0, ch - 1.0, ch * 0.5, 1.0 * k, if stream { acc } else { WHITE }, 0.28 * an);
                self.txt_ls(label, ex + 12.0 * k, fy + 50.0 * k, 10.0 * k, true, if stream { acc } else { WHITE }, 0.95 * an, None, 1.5 * k);
                if self.set.badges && !self.fmt_info.0.is_empty() {
                    let (f, lossless) = self.fmt_info.clone();
                    let hires = lossless && ["24-bit", "32-bit", "96 kHz", "192 kHz", "88.2 kHz", "176.4 kHz"].iter().any(|m| f.contains(m));
                    let text = if hires { format!("HI-RES · {f}") } else if lossless { format!("LOSSLESS · {f}") } else { f.clone() }.to_uppercase();
                    let tw = self.cv.fonts.measure_ls(&text, 10.0 * k, true, 1.2 * k);
                    let bx = ex + cw + 8.0 * k;
                    let col = if lossless { [1.0, 0.82, 0.40] } else { WHITE };
                    fill_rr(&mut self.cv.frame, bx, fy + 35.0 * k, tw + 24.0 * k, ch, ch * 0.5, col, if lossless { 0.16 } else { 0.07 } * an);
                    stroke_rr(&mut self.cv.frame, bx + 0.5, fy + 35.5 * k, tw + 23.0 * k, ch - 1.0, ch * 0.5, 1.0 * k, col, if lossless { 0.35 } else { 0.14 } * an);
                    self.txt_ls(&text, bx + 12.0 * k, fy + 50.0 * k, 10.0 * k, true, col, (if lossless { 0.95 } else { 0.6 }) * an, None, 1.2 * k);
                }
            }

            let tw = (left_w - 90.0 * k).min(asz + 80.0 * k).max(160.0 * k);
            let tx = lcx - tw * 0.5;
            let mut y = art_top + asz + 54.0 * k;
            self.txt_ls(&title, tx, y + (1.0 - tf) * 8.0 * k, 28.0 * k, true, WHITE, an * tf, Some(tw), -0.4 * k);
            y += 32.0 * k;
            self.txt(&sub, tx, y, 17.0 * k, false, acc, an * tf, Some(tw));
            y += 40.0 * k;
            self.slider(ID_NPSEEK, tx, y, tw, frac, an, np_on);
            let (t0, t1) = (fmt_time(pos), fmt_time(dur));
            self.txt(&t0, tx, y + 24.0 * k, 11.5 * k, false, WHITE, 0.5 * an, None);
            let w1 = self.cv.fonts.measure(&t1, 11.5 * k, false);
            self.txt(&t1, tx + tw - w1, y + 24.0 * k, 11.5 * k, false, WHITE, 0.5 * an, None);
            y += 76.0 * k;
            let (sh_on, rep) = (self.shuffle, self.repeat);
            self.toggle_btn(ID_SHUF, lcx - 148.0 * k, y, Icon::Shuffle, sh_on, false, 24.0 * k, an, np_on);
            self.round_btn(ID_PREV, lcx - 86.0 * k, y, 27.0 * k, Icon::Prev, 27.0 * k, an, np_on);
            self.play_btn(lcx, y, 35.0 * k, 32.0 * k, an, np_on);
            self.round_btn(ID_NEXT, lcx + 86.0 * k, y, 27.0 * k, Icon::Next, 27.0 * k, an, np_on);
            self.toggle_btn(ID_REP, lcx + 148.0 * k, y, Icon::Repeat, rep != Repeat::Off, rep == Repeat::One, 24.0 * k, an, np_on);
            y += 62.0 * k;
            let vw = (tw * 0.55).max(120.0 * k);
            icon(&mut self.cv.frame, Icon::Volume, lcx - vw * 0.5 - 22.0 * k, y, 19.0 * k, WHITE, 0.58 * an);
            let v = if self.drag == Some(ID_NPVOL) { self.drag_frac } else { self.volume };
            self.slider(ID_NPVOL, lcx - vw * 0.5, y, vw, v, an, np_on);

            if wide {
                let (rx, ry, rw, rh) = (fx + left_w, fy + 40.0 * k, fw - left_w - 56.0 * k, fh - 80.0 * k);
                if self.lyrics.is_empty() {
                    self.draw_up_next(rx, ry, rw, rh, an, np_on);
                } else {
                    self.draw_lyrics(rx, ry, rw, rh, an);
                }
            }
        }
    }

    fn draw_up_next(&mut self, x: f32, y: f32, w: f32, h: f32, a: f32, active: bool) {
        let k = self.k;
        let rh = 66.0 * k;
        let max_rows = (((h - 120.0 * k) / rh) as usize).clamp(1, 8);
        let items = self.up_next(max_rows);
        self.txt_ls("UP NEXT", x + 12.0 * k, y + 52.0 * k, 11.5 * k, true, WHITE, 0.5 * a, None, 1.9 * k);
        let stream = self.ytrack.is_some();
        let sub = if stream { "From your YouTube Music search" } else { "From your library" };
        self.txt(sub, x + 12.0 * k, y + 78.0 * k, 13.0 * k, false, WHITE, 0.4 * a, None);
        if items.is_empty() {
            self.txt("Nothing queued after this track.", x + 12.0 * k, y + 130.0 * k, 15.0 * k, false, WHITE, 0.4 * a, None);
            return;
        }
        let top = y + 100.0 * k;
        for (n, (t, ar, j, yid)) in items.into_iter().enumerate() {
            let Some(j) = j else { continue };
            let id = ID_UPNEXT + j as u32;
            let ry = top + n as f32 * rh;
            let hv = self.hov(id);
            if hv > 0.01 {
                fill_rr(&mut self.cv.frame, x, ry + 2.0 * k, w, rh - 4.0 * k, 14.0 * k, WHITE, 0.07 * hv * a);
            }
            let ts = 46.0 * k;
            match yid {
                Some(id_) => {
                    let tr = YtTrack { id: id_, title: t.clone(), artist: ar.clone(), album: String::new(), dur: 0.0, art_url: String::new() };
                    self.cover_yt(&tr, x + 8.0 * k, ry + (rh - ts) * 0.5, ts, ts, 10.0 * k, a);
                }
                None => self.cover(Some(j), x + 8.0 * k, ry + (rh - ts) * 0.5, ts, ts, 10.0 * k, a, false),
            }
            self.txt(&t, x + 68.0 * k, ry + 28.0 * k, 15.5 * k, true, WHITE, a, Some(w - 90.0 * k));
            self.txt(&ar, x + 68.0 * k, ry + 48.0 * k, 12.5 * k, false, WHITE, 0.52 * a, Some(w - 90.0 * k));
            if active {
                self.hit(id, x, ry, w, rh);
            }
        }
    }

    fn draw_lyrics(&mut self, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let k = self.k;
        let px = 34.0 * k;
        let lh = px * 1.28;
        let gap = 26.0 * k;
        let mut wrapped: Vec<Vec<String>> = Vec::with_capacity(self.lyrics.len());
        for (_, s) in &self.lyrics {
            let s = if s.is_empty() { "♪".to_string() } else { s.clone() };
            wrapped.push(wrap(&mut self.cv.fonts, &s, px, true, w - 10.0 * k));
        }
        let mut centers = Vec::with_capacity(wrapped.len());
        let mut acc = 0.0;
        for l in &wrapped {
            let hh = l.len() as f32 * lh;
            centers.push(acc + hh * 0.5);
            acc += hh + gap;
        }
        let la = self.lyric_active.clamp(0.0, (centers.len() - 1) as f32);
        let (i0, fr) = (la.floor() as usize, la.fract());
        let i1 = (i0 + 1).min(centers.len() - 1);
        let focus = lerp(centers[i0], centers[i1], fr);
        let mid = y + h * 0.5;
        for (i, lines) in wrapped.iter().enumerate() {
            let cy = mid + centers[i] - focus;
            let hh = lines.len() as f32 * lh;
            if cy + hh < y || cy - hh > y + h {
                continue;
            }
            let d = (i as f32 - self.lyric_active).abs();
            let emph = 1.0 - smoothstep(0.0, 1.4, d);
            let edge = smoothstep(0.0, 70.0 * k, cy - y) * smoothstep(0.0, 70.0 * k, y + h - cy);
            let alpha = lerp(0.26, 1.0, emph) * edge * a;
            let off = (1.0 - emph) * -8.0 * k;
            for (j, l) in lines.iter().enumerate() {
                let by = cy - hh * 0.5 + (j as f32 + 0.8) * lh;
                self.txt_ls(l, x + off + 8.0 * k, by, px, true, WHITE, alpha, None, -0.3 * k);
            }
        }
    }

    fn draw_toast(&mut self, mini: [f32; 4]) {
        let p = self.toast_sp.x.clamp(0.0, 1.0);
        let Some((msg, _)) = self.toast.clone() else {
            if p < 0.02 {
                return;
            }
            return;
        };
        if p < 0.02 {
            return;
        }
        let k = self.k;
        let w = self.w as f32;
        let tw = self.cv.fonts.measure(&msg, 13.5 * k, false).min(w - 360.0 * k).max(120.0 * k);
        let (bw, bh) = (tw + 56.0 * k, 44.0 * k);
        let bx = mini[0] + (mini[2] - bw) * 0.5;
        let by = mini[1] - 18.0 * k - bh + (1.0 - p) * 18.0 * k;
        let a = p * (1.0 - smoothstep(0.0, 0.5, self.np.x));
        self.shadow(bx, by, bw, bh, bh * 0.5, 22.0 * k, 8.0 * k, 0.5 * a);
        fill_rr(&mut self.cv.frame, bx, by, bw, bh, bh * 0.5, [0.07, 0.075, 0.115], 0.96 * a);
        stroke_rr(&mut self.cv.frame, bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, bh * 0.5, 1.0 * k, WHITE, 0.14 * a);
        let acc = self.accent();
        fill_circle(&mut self.cv.frame, bx + 22.0 * k, by + bh * 0.5, 3.5 * k, acc, a);
        self.txt(&msg, bx + 38.0 * k, by + bh * 0.5 + 4.8 * k, 13.5 * k, false, WHITE, 0.95 * a, Some(tw));
    }
}

fn lighten(c: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(c[0], 1.0, t), lerp(c[1], 1.0, t), lerp(c[2], 1.0, t)]
}

/// Parallel bilinear upscale of the low-res ambient canvas with film grain baked in.
fn upscale_grain(src: &Pixmap, dst: &mut Pixmap, grain: &[i8]) {
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let (dw, dh) = (dst.width() as usize, dst.height() as usize);
    let sd = src.data();
    let xs: Vec<(usize, usize, f32)> = (0..dw)
        .map(|x| {
            let fx = ((x as f32 + 0.5) * sw as f32 / dw as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = fx.floor() as usize;
            (x0 * 4, (x0 + 1).min(sw - 1) * 4, fx - x0 as f32)
        })
        .collect();
    dst.data_mut().par_chunks_mut(dw * 4).enumerate().for_each(|(y, row)| {
        let fy = ((y as f32 + 0.5) * sh as f32 / dh as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let ty = fy - y0 as f32;
        let (r0, r1) = (&sd[y0 * sw * 4..(y0 + 1) * sw * 4], &sd[y1 * sw * 4..(y1 + 1) * sw * 4]);
        let g = &grain[(y & 255) * 256..(y & 255) * 256 + 256];
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let (a, b, tx) = xs[x];
            let n = g[x & 255] as f32;
            for c in 0..3 {
                let top = r0[a + c] as f32 * (1.0 - tx) + r0[b + c] as f32 * tx;
                let bot = r1[a + c] as f32 * (1.0 - tx) + r1[b + c] as f32 * tx;
                px[c] = (top * (1.0 - ty) + bot * ty + n).clamp(0.0, 255.0) as u8;
            }
            px[3] = 255;
        }
    });
}
