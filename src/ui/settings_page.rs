//! Settings page: account, equalizer, automix, addons.
use super::*;
use crate::audio::eq_curve_db;
use crate::settings::{BAND_LABEL, PRESETS};

impl App {
    fn card(&mut self, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let k = self.k;
        vgrad_rr(&mut self.cv.frame, x, y, w, h, 24.0 * k, (WHITE, 0.060 * a), (WHITE, 0.030 * a));
        stroke_rr(&mut self.cv.frame, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 24.0 * k, 1.0 * k, WHITE, 0.10 * a);
    }

    fn switch(&mut self, id: u32, x: f32, y: f32, on: bool, a: f32) {
        let k = self.k;
        let sp = self.swv.entry(id).or_insert_with(|| Spring::tuned(on as u8 as f32, 260.0, 24.0));
        sp.set(on as u8 as f32);
        let t = sp.x.clamp(0.0, 1.0);
        let acc = self.accent();
        let (w, h) = (48.0 * k, 28.0 * k);
        let col = [lerp(0.30, acc[0], t), lerp(0.31, acc[1], t), lerp(0.36, acc[2], t)];
        fill_rr(&mut self.cv.frame, x, y, w, h, h * 0.5, col, lerp(0.55, 0.95, t) * a);
        stroke_rr(&mut self.cv.frame, x + 0.5, y + 0.5, w - 1.0, h - 1.0, h * 0.5, 1.0 * k, WHITE, 0.14 * a);
        let kx = x + h * 0.5 + t * (w - h);
        fill_circle(&mut self.cv.frame, kx, y + h * 0.5 + 1.0 * k, h * 0.40, [0.0, 0.0, 0.0], 0.25 * a);
        fill_circle(&mut self.cv.frame, kx, y + h * 0.5, h * 0.40, WHITE, a);
    }

    /// Title + subtitle on the left, switch on the right; the whole row is clickable.
    fn toggle_row(&mut self, id: u32, x: f32, y: f32, w: f32, title: &str, sub: &str, on: bool, a: f32, active: bool) {
        let k = self.k;
        let hv = self.hov(id);
        if hv > 0.01 {
            fill_rr(&mut self.cv.frame, x + 8.0 * k, y, w - 16.0 * k, 60.0 * k, 14.0 * k, WHITE, 0.04 * hv * a);
        }
        self.txt(title, x + 24.0 * k, y + 26.0 * k, 15.5 * k, true, WHITE, a, Some(w - 140.0 * k));
        self.txt(sub, x + 24.0 * k, y + 47.0 * k, 12.5 * k, false, WHITE, 0.5 * a, Some(w - 140.0 * k));
        self.switch(id, x + w - 24.0 * k - 48.0 * k, y + 16.0 * k, on, a);
        if active {
            self.hit(id, x + 8.0 * k, y, w - 16.0 * k, 60.0 * k);
        }
    }

    fn card_head(&mut self, x: f32, y: f32, title: &str, sub: &str, a: f32) {
        let k = self.k;
        self.txt_ls(title, x + 24.0 * k, y + 38.0 * k, 20.0 * k, true, WHITE, a, None, -0.2 * k);
        self.txt(sub, x + 24.0 * k, y + 60.0 * k, 12.5 * k, false, WHITE, 0.5 * a, None);
    }

    pub(super) fn page_settings(&mut self, x: f32, y0: f32, cw: f32, a: f32, on: bool) -> f32 {
        let k = self.k;
        let w = cw.min(900.0 * k);
        let acc = self.accent();
        let mut y = y0;

        // ── account ──
        let signed = self.auth.is_some();
        let ah = if signed { 112.0 } else { 150.0 } * k;
        self.card(x, y, w, ah, a);
        let (ax, ay) = (x + 24.0 * k, y + 24.0 * k);
        fill_circle(&mut self.cv.frame, ax + 32.0 * k, ay + 32.0 * k, 32.0 * k, acc, if signed { 0.9 } else { 0.18 } * a);
        icon(&mut self.cv.frame, Icon::User, ax + 32.0 * k, ay + 32.0 * k, 34.0 * k, if signed { INK } else { WHITE }, if signed { 1.0 } else { 0.7 } * a);
        let tx = ax + 84.0 * k;
        if signed {
            let name = self.account.clone().unwrap_or_else(|| "YouTube Music account".into());
            self.eyebrow("Signed in", tx, y + 36.0 * k, a);
            self.txt_ls(&name, tx, y + 66.0 * k, 22.0 * k, true, WHITE, a, Some(w - 360.0 * k), -0.3 * k);
            let sub = match &self.pl_state {
                PlState::Loading => "Loading your playlists…".to_string(),
                PlState::Error(e) => e.chars().take(80).collect(),
                PlState::Idle => format!("{} playlists synced to Home", self.playlists.len()),
            };
            self.txt(&sub, tx, y + 90.0 * k, 12.5 * k, false, WHITE, 0.5 * a, Some(w - 360.0 * k));
            self.pill_btn(ID_SIGNOUT, x + w - 150.0 * k, y + 20.0 * k, 126.0 * k, 40.0 * k, "Sign out", None, false, a, on);
            self.pill_btn(ID_REFRESH_PL, x + w - 150.0 * k, y + 66.0 * k, 126.0 * k, 40.0 * k, "Refresh", Some(Icon::Refresh), false, a, on);
        } else {
            self.txt_ls("Sign in to YouTube Music", tx, y + 48.0 * k, 21.0 * k, true, WHITE, a, None, -0.3 * k);
            self.txt("Your playlists and Liked songs appear on Home automatically.", tx, y + 72.0 * k, 13.5 * k, false, WHITE, 0.6 * a, Some(w - 300.0 * k));
            self.txt("Export cookies.txt from a browser where you are signed in at music.youtube.com,", tx, y + 98.0 * k, 12.0 * k, false, WHITE, 0.42 * a, Some(w - 300.0 * k));
            self.txt("then choose the file. It stays on this computer and Sign out deletes it.", tx, y + 116.0 * k, 12.0 * k, false, WHITE, 0.42 * a, Some(w - 300.0 * k));
            self.pill_btn(ID_SIGNIN, x + w - 240.0 * k, y + 24.0 * k, 216.0 * k, 46.0 * k, "Choose cookies.txt", Some(Icon::User), true, a, on);
        }
        y += ah + 22.0 * k;

        // ── equalizer ──
        let eh = 452.0 * k;
        self.card(x, y, w, eh, a);
        self.card_head(x, y, "Equalizer", "10 bands with preamp. Changes are heard instantly.", a);
        let eq_on = self.set.eq_on;
        self.switch(ID_EQ_ON, x + w - 72.0 * k, y + 28.0 * k, eq_on, a);
        if on {
            self.hit(ID_EQ_ON, x + w - 80.0 * k, y + 20.0 * k, 64.0 * k, 44.0 * k);
        }
        // presets
        let cur_preset = self.set.preset_index();
        let mut px = x + 24.0 * k;
        let py = y + 82.0 * k;
        for (i, (name, _)) in PRESETS.iter().enumerate() {
            let id = ID_PRESET + i as u32;
            let tw = self.cv.fonts.measure(name, 13.0 * k, true) + 30.0 * k;
            if px + tw > x + w - 24.0 * k {
                break;
            }
            let hv = self.hov(id);
            let sel = if cur_preset == Some(i) && eq_on { 1.0 } else { 0.0 };
            fill_rr(&mut self.cv.frame, px, py, tw, 34.0 * k, 17.0 * k, if sel > 0.5 { acc } else { WHITE }, (if sel > 0.5 { 0.9 } else { 0.06 + 0.08 * hv }) * a);
            if sel < 0.5 {
                stroke_rr(&mut self.cv.frame, px + 0.5, py + 0.5, tw - 1.0, 33.0 * k, 17.0 * k, 1.0 * k, WHITE, 0.12 * a);
            }
            self.txt(name, px + 15.0 * k, py + 22.0 * k, 13.0 * k, true, if sel > 0.5 { INK } else { WHITE }, (0.85 + 0.15 * hv) * a, None);
            if on {
                self.hit(id, px, py, tw, 34.0 * k);
            }
            px += tw + 10.0 * k;
        }
        // graph area
        let gx = x + 56.0 * k;
        let gw = w - 112.0 * k;
        let gy = y + 136.0 * k;
        let gh = 210.0 * k;
        let dim = if eq_on { 1.0 } else { 0.45 };
        // dB grid
        for (db, lab) in [(12.0f32, "+12"), (0.0, "0"), (-12.0, "−12")] {
            let yy = gy + (12.0 - db) / 24.0 * gh;
            fill_rr(&mut self.cv.frame, gx, yy - 0.5 * k, gw, 1.0 * k, 0.5 * k, WHITE, if db == 0.0 { 0.16 } else { 0.06 } * a);
            self.txt(lab, x + 20.0 * k, yy + 4.0 * k, 10.5 * k, false, WHITE, 0.35 * a, None);
        }
        // response curve (drawn as a dense run of dots: cheap and smooth enough)
        let gains = self.set.eq;
        let pre = self.set.preamp;
        let n = 120;
        let mut prev: Option<(f32, f32)> = None;
        for i in 0..=n {
            let f = 20.0 * (20000.0f32 / 20.0).powf(i as f32 / n as f32);
            let db = (if eq_on { eq_curve_db(&gains, pre, f) } else { 0.0 }).clamp(-12.0, 12.0);
            let (cx, cy) = (gx + gw * (f / 20.0).ln() / (20000.0f32 / 20.0).ln(), gy + (12.0 - db) / 24.0 * gh);
            if let Some((px_, py_)) = prev {
                let steps = (((cx - px_).hypot(cy - py_)) / (1.2 * k)).ceil().max(1.0) as i32;
                for s_ in 0..steps {
                    let t = s_ as f32 / steps as f32;
                    fill_circle(&mut self.cv.frame, lerp(px_, cx, t), lerp(py_, cy, t), 1.6 * k, acc, 0.9 * dim * a);
                }
            }
            prev = Some((cx, cy));
        }
        // band sliders, evenly spaced under the curve's x range (labels give the frequency)
        for b in 0..BANDS {
            let id = ID_BAND + b as u32;
            let bx = gx + gw * (b as f32 + 0.5) / BANDS as f32;
            let v = self.set.eq[b];
            let (ty, th) = (gy, gh);
            let hv = self.hov(id).max(if self.drag == Some(id) { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
            fill_rr(&mut self.cv.frame, bx - 2.0 * k, ty, 4.0 * k, th, 2.0 * k, WHITE, 0.09 * a);
            let ky = ty + (12.0 - v) / 24.0 * th;
            let zy = ty + th * 0.5;
            let (top, bot) = if ky < zy { (ky, zy) } else { (zy, ky) };
            fill_rr(&mut self.cv.frame, bx - 2.0 * k, top, 4.0 * k, (bot - top).max(0.5), 2.0 * k, acc, 0.9 * dim * a);
            fill_circle(&mut self.cv.frame, bx, ky + 1.5 * k, (8.0 + 2.0 * hv) * k, [0.0, 0.0, 0.0], 0.28 * a);
            fill_circle(&mut self.cv.frame, bx, ky, (7.5 + 2.0 * hv) * k, WHITE, a * (0.7 + 0.3 * dim));
            self.vsliders.insert(id, (ty, th));
            let lab = BAND_LABEL[b];
            let lw = self.cv.fonts.measure(lab, 11.5 * k, true);
            self.txt(lab, bx - lw * 0.5, gy + gh + 22.0 * k, 11.5 * k, true, WHITE, 0.5 * a, None);
            if hv > 0.05 || v != 0.0 {
                let t = format!("{v:+.1}");
                let tw = self.cv.fonts.measure(&t, 10.5 * k, false);
                self.txt(&t, bx - tw * 0.5, gy - 10.0 * k, 10.5 * k, false, WHITE, (0.35 + 0.4 * hv) * a, None);
            }
            if on {
                self.hit(id, bx - 20.0 * k, ty - 10.0 * k, 40.0 * k, th + 20.0 * k);
            }
        }
        // preamp
        let by = y + eh - 36.0 * k;
        self.txt("Preamp", x + 24.0 * k, by + 5.0 * k, 13.5 * k, true, WHITE, 0.85 * a, None);
        let sx = x + 100.0 * k;
        let sw = (w - 100.0 * k - 190.0 * k).max(80.0);
        self.slider(ID_PREAMP, sx, by, sw, (pre + 12.0) / 24.0, a * dim.max(0.6), on);
        self.txt(&format!("{:+.1} dB", pre), sx + sw + 18.0 * k, by + 5.0 * k, 13.0 * k, false, WHITE, 0.6 * a, None);
        self.pill_btn(ID_EQ_RESET, x + w - 112.0 * k, by - 18.0 * k, 88.0 * k, 36.0 * k, "Reset", None, false, a, on);
        y += eh + 22.0 * k;

        // ── automix ──
        let mh = 24.0 * k + 76.0 * k + 64.0 * k + 64.0 * k + 12.0 * k;
        self.card(x, y, w, mh, a);
        self.card_head(x, y, "Automix", "Songs flow into each other. Crossfade, then keep the music going.", a);
        let am = self.set.automix;
        self.toggle_row(ID_AUTOMIX, x, y + 78.0 * k, w, "Crossfade between songs", "The next song fades in while the current one fades out. Works for your library and streams.", am, a, on);
        // fade length
        let fy = y + 78.0 * k + 64.0 * k;
        self.txt("Fade length", x + 24.0 * k, fy + 30.0 * k, 15.0 * k, true, WHITE, (if am { 0.9 } else { 0.45 }) * a, None);
        let fsx = x + 150.0 * k;
        let fsw = (w - 150.0 * k - 110.0 * k).max(80.0);
        self.slider(ID_FADE, fsx, fy + 25.0 * k, fsw, (self.set.fade - 1.0) / 11.0, a * if am { 1.0 } else { 0.5 }, on);
        self.txt(&format!("{:.1} s", self.set.fade), fsx + fsw + 18.0 * k, fy + 30.0 * k, 13.0 * k, false, WHITE, 0.6 * a, None);
        let sim = self.set.autoplay_similar;
        self.toggle_row(ID_SIMILAR, x, fy + 56.0 * k, w, "Keep playing similar songs", "When a YouTube Music queue ends, continue with songs like the last one.", sim, a, on);
        y += mh + 22.0 * k;

        // ── addons ──
        let ldn = self.lib.iter().filter(|t| t.path.extension().and_then(|e| e.to_str()).map_or(false, |e| is_lossless_ext(&e.to_ascii_lowercase()))).count();
        let dh = 78.0 * k + 3.0 * 64.0 * k + 14.0 * k;
        self.card(x, y, w, dh, a);
        self.card_head(x, y, "Addons", "Lossless playback and audio quality.", a);
        let ls = if self.set.lossless { format!("FLAC, ALAC, WAV and AIFF are scanned and played bit-perfect. {ldn} in your library.") } else { "Lossless files are hidden from your library.".to_string() };
        let (l, hq, bd) = (self.set.lossless, self.set.hq_resample, self.set.badges);
        self.toggle_row(ID_LOSSLESS, x, y + 78.0 * k, w, "Lossless & FLAC support", &ls, l, a, on);
        self.toggle_row(ID_HQ, x, y + 142.0 * k, w, "High-quality resampling", "Cubic interpolation when a song's sample rate differs from your output device.", hq, a, on);
        self.toggle_row(ID_BADGES, x, y + 206.0 * k, w, "Quality badges", "Show FLAC / Hi-Res / Lossless labels in the player.", bd, a, on);
        y += dh;
        y - y0
    }
}
