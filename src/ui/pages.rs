//! Home, Search, Library and YouTube Music pages.
use super::*;

enum ArtRef {
    Local(usize),
    Yt(YtTrack),
}

struct RowData {
    title: String,
    artist: String,
    album: String,
    dur: f32,
    playing: bool,
    art: ArtRef,
}

impl App {
    pub(super) fn eyebrow(&mut self, s: &str, x: f32, y: f32, a: f32) {
        let k = self.k;
        self.txt_ls(&s.to_uppercase(), x, y, 11.0 * k, true, WHITE, 0.46 * a, None, 2.0 * k);
    }

    /// Solid (white) or ghost pill button with an optional leading icon.
    pub(super) fn pill_btn(&mut self, id: u32, x: f32, y: f32, w: f32, h: f32, label: &str, ic: Option<Icon>, solid: bool, a: f32, active: bool) {
        let k = self.k;
        let hv = self.hov(id);
        let pr = self.prs(id);
        let g = (hv * 2.0 - pr * 2.5) * k;
        let (bx, by, bw, bh) = (x - g, y - g, w + 2.0 * g, h + 2.0 * g);
        let r = bh * 0.5;
        let fg = if solid { INK } else { WHITE };
        if solid {
            self.shadow(bx, by, bw, bh, r, 16.0 * k, 6.0 * k, 0.35 * a);
            fill_rr(&mut self.cv.frame, bx, by, bw, bh, r, WHITE, (0.93 + 0.07 * hv) * a);
        } else {
            fill_rr(&mut self.cv.frame, bx, by, bw, bh, r, WHITE, (0.06 + 0.07 * hv) * a);
            stroke_rr(&mut self.cv.frame, bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, r, 1.0 * k, WHITE, (0.16 + 0.10 * hv) * a);
        }
        let px = 15.0 * k;
        let tw = self.cv.fonts.measure(label, px, true);
        let iw = if ic.is_some() { 24.0 * k } else { 0.0 };
        let sx = x + (w - tw - iw) * 0.5;
        if let Some(i) = ic {
            icon(&mut self.cv.frame, i, sx + 8.0 * k, y + h * 0.5, 19.0 * k, fg, a);
        }
        self.txt(label, sx + iw, y + h * 0.5 + 5.2 * k, px, true, fg, a, None);
        if active {
            self.hit(id, x, y, w, h);
        }
    }

    fn search_field(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, placeholder: &str, a: f32, busy: bool, hint: bool) {
        let k = self.k;
        let hv = self.hov(ID_SEARCH);
        self.shadow(x, y, w, h, h * 0.5, 22.0 * k, 8.0 * k, 0.35 * a);
        vgrad_rr(&mut self.cv.frame, x, y, w, h, h * 0.5, ([0.05, 0.055, 0.09], 0.72 * a), ([0.03, 0.033, 0.06], 0.72 * a));
        stroke_rr(&mut self.cv.frame, x + 0.5, y + 0.5, w - 1.0, h - 1.0, h * 0.5, 1.0 * k, WHITE, (0.13 + 0.05 * hv) * a);
        icon(&mut self.cv.frame, Icon::Search, x + 30.0 * k, y + h * 0.5, 21.0 * k, WHITE, 0.7 * a);
        let empty = text.is_empty();
        let shown = if empty { placeholder } else { text };
        let maxw = w - 150.0 * k;
        self.txt(shown, x + 56.0 * k, y + h * 0.5 + 6.0 * k, 17.0 * k, false, WHITE, if empty { 0.42 } else { 1.0 } * a, Some(maxw));
        if (self.time * 1.8).sin() > 0.0 {
            let tw = if empty { 0.0 } else { self.cv.fonts.measure(text, 17.0 * k, false).min(maxw) };
            fill_rr(&mut self.cv.frame, x + 57.0 * k + tw, y + h * 0.5 - 10.0 * k, 1.8 * k, 20.0 * k, k, WHITE, 0.9 * a);
        }
        if busy {
            spinner(&mut self.cv.frame, x + w - 28.0 * k, y + h * 0.5, 8.0 * k, self.time, WHITE, 0.8 * a);
        } else if !empty {
            if hint {
                let hw = self.cv.fonts.measure("Enter ↵", 11.5 * k, true);
                self.txt_ls("Enter ↵", x + w - 60.0 * k - hw, y + h * 0.5 + 4.2 * k, 11.5 * k, true, WHITE, 0.38 * a, None, 0.3 * k);
            }
            let ch = self.hov(ID_CLEAR);
            icon(&mut self.cv.frame, Icon::Close, x + w - 28.0 * k, y + h * 0.5, 20.0 * k, WHITE, (0.5 + 0.4 * ch) * a);
            self.hit(ID_CLEAR, x + w - 46.0 * k, y, 46.0 * k, h);
        }
    }

    fn section(&mut self, s: &str, x: f32, y: f32, a: f32) {
        let k = self.k;
        self.txt_ls(s, x, y + 20.0 * k, 21.0 * k, true, WHITE, a, None, -0.2 * k);
    }

    // ───────────────────────── page shell ─────────────────────────

    pub(super) fn draw_page(&mut self) {
        let k = self.k;
        let (w, h) = (self.w as f32, self.h as f32);
        let np = self.np.x.clamp(0.0, 1.0);
        let pe = self.page_enter.x.clamp(0.0, 1.0);
        let a = pe * (1.0 - 0.6 * np);
        let x = 274.0 * k;
        let cw = (w - x - 34.0 * k).max(100.0);
        let mut y = 38.0 * k - self.scroll + (1.0 - self.page_enter.x) * 22.0 * k;
        let base_on = np < 0.05;

        let (eyebrow, title, sub) = match self.page {
            Page::Home => ("Lushbeat", "Listen now", if self.lib.is_empty() { "Add your music to begin".to_string() } else { format!("{} songs in your library", self.lib.len()) }),
            Page::Search => ("Find", "Search", "Your library".to_string()),
            Page::Library => ("Collection", "Library", if self.scanning { format!("{} songs · scanning…", self.lib.len()) } else { format!("{} songs", self.lib.len()) }),
            Page::Stream => ("Stream", "YouTube Music", if self.ylabel.is_empty() || self.ylast != self.ylabel { "Search songs and play them instantly".to_string() } else { "Playlist".to_string() }),
            Page::Settings => ("Preferences", "Settings", "Sound, automix, addons and your account".to_string()),
        };
        self.eyebrow(eyebrow, x + 1.0 * k, y + 14.0 * k, a);
        self.txt_ls(title, x, y + 60.0 * k, 44.0 * k, true, WHITE, a, None, -1.0 * k);
        if !sub.is_empty() {
            self.txt(&sub, x + 1.0 * k, y + 88.0 * k, 14.5 * k, false, WHITE, 0.5 * a, None);
        }
        y += 116.0 * k;
        let mut content_h = 116.0 * k;

        match self.page {
            Page::Home => content_h += self.page_home(x, y, cw, a, base_on),
            Page::Library => {
                let n = self.lib.len();
                content_h += self.local_rows((0..n).collect::<Vec<_>>().as_slice(), x, y, cw, a, base_on);
            }
            Page::Search => {
                let (bw, bh) = (cw.min(640.0 * k), 54.0 * k);
                let q = self.query.clone();
                self.search_field(x, y - 4.0 * k, bw, bh, &q, "Songs, artists, albums", a, false, false);
                y += 76.0 * k;
                content_h += 76.0 * k;
                if self.query.is_empty() {
                    self.txt("Start typing to search your library.", x, y + 20.0 * k, 15.5 * k, false, WHITE, 0.45 * a, None);
                } else if self.results.is_empty() {
                    self.txt("No matches in your library.", x, y + 20.0 * k, 15.5 * k, false, WHITE, 0.45 * a, None);
                    self.pill_btn(ID_OPEN_STREAM, x, y + 44.0 * k, 232.0 * k, 44.0 * k, "Try YouTube Music", Some(Icon::Stream), false, a, base_on);
                } else {
                    let idxs = self.results.clone();
                    content_h += self.local_rows(&idxs, x, y, cw, a, base_on);
                }
            }
            Page::Stream => content_h += self.page_stream(x, y, cw, a, base_on),
            Page::Settings => content_h += self.page_settings(x, y, cw, a, base_on),
        }
        self.scroll_max = (content_h + 36.0 * k + 130.0 * k - h).max(0.0);
        self.scroll_t = self.scroll_t.clamp(0.0, self.scroll_max);
    }

    // ───────────────────────── home ─────────────────────────

    fn page_home(&mut self, x: f32, y0: f32, cw: f32, a: f32, base_on: bool) -> f32 {
        let k = self.k;
        let mut y = y0;
        let hero_h = 238.0 * k;
        self.hero(x, y, cw, hero_h, a, base_on);
        y += hero_h + 38.0 * k;
        let mut total = hero_h + 38.0 * k;
        let used = self.home_shelves(x, y, cw, a, base_on);
        y += used;
        total += used;
        if self.lib.is_empty() {
            return total;
        }
        self.section("Jump back in", x, y, a);
        y += 46.0 * k;
        total += 46.0 * k;
        let cs = 164.0 * k;
        let gap = 24.0 * k;
        let n = (((cw + gap) / (cs + gap)) as usize).clamp(1, 8).min(self.lib.len());
        for i in 0..n {
            let id = ID_CARD + i as u32;
            let cx = x + i as f32 * (cs + gap);
            let hv = self.hov(id);
            let pr = self.prs(id);
            let e = ease_out_cubic((self.page_t - 0.05 * i as f32) / 0.5);
            let sc = 1.0 + 0.04 * hv - 0.035 * pr;
            let (sw_, yy) = (cs * sc, y + (1.0 - e) * 24.0 * k);
            let ox = cx - (sw_ - cs) * 0.5;
            let oy = yy - (sw_ - cs) * 0.5 - 4.0 * k * hv;
            self.shadow(ox, oy, sw_, sw_, 18.0 * k, (26.0 + 10.0 * hv) * k, (12.0 + 4.0 * hv) * k, (0.50 + 0.15 * hv) * a * e);
            self.cover(Some(i), ox, oy, sw_, sw_, 18.0 * k, a * e, false);
            stroke_rr(&mut self.cv.frame, ox + 0.5, oy + 0.5, sw_ - 1.0, sw_ - 1.0, 18.0 * k, 1.0 * k, WHITE, 0.10 * a * e);
            let (title, artist) = (self.lib[i].title.clone(), self.lib[i].artist.clone());
            self.txt(&title, cx, yy + cs + 26.0 * k, 14.5 * k, true, WHITE, a * e, Some(cs));
            self.txt(&artist, cx, yy + cs + 45.0 * k, 12.5 * k, false, WHITE, 0.5 * a * e, Some(cs));
            if hv > 0.02 {
                let (pcx, pcy) = (ox + sw_ - 32.0 * k, oy + sw_ - 32.0 * k);
                fill_circle(&mut self.cv.frame, pcx, pcy + 1.5 * k, 21.0 * k * (0.6 + 0.4 * hv), [0.0, 0.0, 0.0], 0.3 * hv * a);
                fill_circle(&mut self.cv.frame, pcx, pcy, 20.0 * k * (0.6 + 0.4 * hv), WHITE, 0.95 * hv * a);
                icon(&mut self.cv.frame, Icon::Play, pcx, pcy, 20.0 * k, INK, hv * a);
            }
            if base_on {
                self.hit(id, cx, yy, cs, cs + 54.0 * k);
            }
        }
        y += cs + 78.0 * k;
        total += cs + 78.0 * k;
        self.section("All songs", x, y, a);
        y += 42.0 * k;
        total += 42.0 * k;
        let idxs: Vec<usize> = (0..self.lib.len().min(40)).collect();
        total += self.local_rows(&idxs, x, y, cw, a, base_on);
        total
    }

    /// Streaming shelves on Home: account playlists (or a sign-in prompt) and recently streamed songs.
    fn home_shelves(&mut self, x: f32, y0: f32, cw: f32, a: f32, on: bool) -> f32 {
        let k = self.k;
        let mut y = y0;
        let cs = 148.0 * k;
        let gap = 22.0 * k;
        let n_fit = (((cw + gap) / (cs + gap)) as usize).clamp(1, 8);
        if self.auth.is_some() && !self.playlists.is_empty() {
            self.section("Your YouTube Music playlists", x, y, a);
            y += 44.0 * k;
            let items: Vec<(String, String, String)> = self.playlists.iter().take(n_fit).map(|p| (p.id.clone(), p.title.clone(), p.sub.clone())).collect();
            for (i, (pid, title, sub)) in items.iter().enumerate() {
                let id = ID_PLAYLIST + i as u32;
                let cx = x + i as f32 * (cs + gap);
                self.shelf_card(id, cx, y, cs, title, sub, self.pl_thumbs.get(pid).is_some(), pid, i, a, on);
            }
            y += cs + 70.0 * k;
        } else if self.auth.is_none() && self.recent.is_empty() {
            let (bw, bh) = (cw.min(820.0 * k), 84.0 * k);
            let acc = self.accent();
            fill_rr(&mut self.cv.frame, x, y, bw, bh, 22.0 * k, WHITE, 0.045 * a);
            dgrad_rr(&mut self.cv.frame, x, y, bw, bh, 22.0 * k, (acc, 0.12 * a), (acc, 0.0));
            stroke_rr(&mut self.cv.frame, x + 0.5, y + 0.5, bw - 1.0, bh - 1.0, 22.0 * k, 1.0 * k, WHITE, 0.11 * a);
            icon(&mut self.cv.frame, Icon::User, x + 40.0 * k, y + bh * 0.5, 26.0 * k, acc, a);
            self.txt("Bring your YouTube Music playlists", x + 76.0 * k, y + 36.0 * k, 16.0 * k, true, WHITE, a, Some(bw - 340.0 * k));
            self.txt("Sign in once and they show up right here.", x + 76.0 * k, y + 60.0 * k, 12.5 * k, false, WHITE, 0.55 * a, Some(bw - 340.0 * k));
            self.pill_btn(ID_GO_SETTINGS, x + bw - 200.0 * k, y + (bh - 42.0 * k) * 0.5, 176.0 * k, 42.0 * k, "Sign in", Some(Icon::User), true, a, on);
            y += bh + 34.0 * k;
        }
        if !self.recent.is_empty() {
            self.section("Recently streamed", x, y, a);
            y += 44.0 * k;
            let items: Vec<(String, String, String)> = self.recent.iter().take(n_fit).map(|t| (t.id.clone(), t.title.clone(), t.artist.clone())).collect();
            for (i, (vid, title, artist)) in items.iter().enumerate() {
                let cx = x + i as f32 * (cs + gap);
                self.shelf_card(ID_RECENT + i as u32, cx, y, cs, title, artist, self.pl_thumbs.contains_key(vid), vid, i, a, on);
            }
            y += cs + 70.0 * k;
        }
        y - y0
    }

    fn shelf_card(&mut self, id: u32, cx: f32, y: f32, cs: f32, title: &str, sub: &str, has_art: bool, key: &str, i: usize, a: f32, on: bool) {
        let k = self.k;
        let hv = self.hov(id);
        let pr = self.prs(id);
        let e = ease_out_cubic((self.page_t - 0.05 * i as f32) / 0.5);
        let sc = 1.0 + 0.04 * hv - 0.035 * pr;
        let (sz, yy) = (cs * sc, y + (1.0 - e) * 20.0 * k);
        let ox = cx - (sz - cs) * 0.5;
        let oy = yy - (sz - cs) * 0.5 - 3.0 * k * hv;
        self.shadow(ox, oy, sz, sz, 18.0 * k, (22.0 + 8.0 * hv) * k, (10.0 + 3.0 * hv) * k, (0.45 + 0.15 * hv) * a * e);
        if has_art {
            if let Some(px) = self.pl_thumbs.get(key) {
                draw_art(&mut self.cv.frame, px, ox, oy, sz, sz, 18.0 * k, a * e);
            }
        } else {
            self.placeholder(title, ox, oy, sz, sz, 18.0 * k, a * e);
        }
        stroke_rr(&mut self.cv.frame, ox + 0.5, oy + 0.5, sz - 1.0, sz - 1.0, 18.0 * k, 1.0 * k, WHITE, 0.10 * a * e);
        self.txt(title, cx, yy + cs + 24.0 * k, 14.0 * k, true, WHITE, a * e, Some(cs));
        self.txt(sub, cx, yy + cs + 42.0 * k, 12.0 * k, false, WHITE, 0.5 * a * e, Some(cs));
        if on {
            self.hit(id, cx, yy, cs, cs + 50.0 * k);
        }
    }

    fn hero(&mut self, x: f32, y: f32, w: f32, h: f32, a: f32, on: bool) {
        let k = self.k;
        let r = 28.0 * k;
        let pal = self.pal;
        let acc = self.accent();
        dgrad_rr(&mut self.cv.frame, x, y, w, h, r, (pal[0], 0.30 * a), (pal[1], 0.07 * a));
        vgrad_rr(&mut self.cv.frame, x, y, w, h, r, (WHITE, 0.05 * a), (BASE, 0.40 * a));
        stroke_rr(&mut self.cv.frame, x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0 * k, WHITE, 0.12 * a);
        // feature: what is playing, else first track, else an invitation
        let feat = self.cur.or(if self.lib.is_empty() { None } else { Some(0) });
        let cs = h - 48.0 * k;
        let (cx0, cy0) = (x + 24.0 * k, y + 24.0 * k);
        let tx = cx0 + cs + 34.0 * k;
        let tw = (w - (tx - x) - 30.0 * k).max(80.0);
        if let Some(i) = feat {
            self.shadow(cx0, cy0, cs, cs, 18.0 * k, 30.0 * k, 14.0 * k, 0.55 * a);
            self.cover(Some(i), cx0, cy0, cs, cs, 18.0 * k, a, false);
            stroke_rr(&mut self.cv.frame, cx0 + 0.5, cy0 + 0.5, cs - 1.0, cs - 1.0, 18.0 * k, 1.0 * k, WHITE, 0.12 * a);
            let (t, ar, al) = (self.lib[i].title.clone(), self.lib[i].artist.clone(), self.lib[i].album.clone());
            let label = if self.cur == Some(i) { if self.playing { "Now playing" } else { "Paused" } } else { "Start listening" };
            self.eyebrow(label, tx, y + 56.0 * k, a);
            self.txt_ls(&t, tx, y + 98.0 * k, 32.0 * k, true, WHITE, a, Some(tw), -0.6 * k);
            self.txt(&ar, tx, y + 126.0 * k, 17.0 * k, false, acc, a, Some(tw));
            if !al.is_empty() {
                self.txt(&al, tx, y + 148.0 * k, 13.0 * k, false, WHITE, 0.45 * a, Some(tw));
            }
            let playing_now = self.cur == Some(i) && self.playing;
            let label = if playing_now { "Pause" } else { "Play" };
            self.pill_btn(ID_HERO_PLAY, tx, y + h - 70.0 * k, 128.0 * k, 46.0 * k, label, Some(if playing_now { Icon::Pause } else { Icon::Play }), true, a, on);
            self.pill_btn(ID_OPEN_STREAM, tx + 142.0 * k, y + h - 70.0 * k, 188.0 * k, 46.0 * k, "YouTube Music", Some(Icon::Stream), false, a, on);
        } else {
            let (ix, iy) = (cx0, cy0);
            fill_rr(&mut self.cv.frame, ix, iy, cs, cs, 18.0 * k, WHITE, 0.05 * a);
            stroke_rr(&mut self.cv.frame, ix + 0.5, iy + 0.5, cs - 1.0, cs - 1.0, 18.0 * k, 1.0 * k, WHITE, 0.10 * a);
            icon(&mut self.cv.frame, Icon::Note, ix + cs * 0.5, iy + cs * 0.5, cs * 0.34, WHITE, 0.35 * a);
            self.eyebrow("Get started", tx, y + 56.0 * k, a);
            self.txt_ls("Bring your music in", tx, y + 98.0 * k, 30.0 * k, true, WHITE, a, Some(tw), -0.5 * k);
            self.txt("Drop a folder on this window, or stream straight from YouTube Music.", tx, y + 126.0 * k, 14.5 * k, false, WHITE, 0.55 * a, Some(tw));
            self.pill_btn(ID_ADD, tx, y + h - 70.0 * k, 156.0 * k, 46.0 * k, "Add folder", Some(Icon::Plus), true, a, on);
            self.pill_btn(ID_OPEN_STREAM, tx + 170.0 * k, y + h - 70.0 * k, 188.0 * k, 46.0 * k, "YouTube Music", Some(Icon::Stream), false, a, on);
        }
    }

    // ───────────────────────── stream ─────────────────────────

    fn page_stream(&mut self, x: f32, y0: f32, cw: f32, a: f32, on: bool) -> f32 {
        let k = self.k;
        let mut y = y0;
        let mut total = 0.0;
        let (bw, bh) = (cw.min(680.0 * k), 54.0 * k);
        let q = self.yq.clone();
        let busy = self.ystatus == YStatus::Searching;
        self.search_field(x, y - 4.0 * k, bw, bh, &q, "Search songs on YouTube Music", a, busy, true);
        y += 76.0 * k;
        total += 76.0 * k;

        // helper banner
        let helper_state = self.helper.clone();
        if helper_state != Helper::Ready {
            let (bx, bwid, bhgt) = (x, cw.min(820.0 * k), 92.0 * k);
            let acc = self.accent();
            fill_rr(&mut self.cv.frame, bx, y, bwid, bhgt, 22.0 * k, WHITE, 0.045 * a);
            dgrad_rr(&mut self.cv.frame, bx, y, bwid, bhgt, 22.0 * k, (acc, 0.13 * a), (acc, 0.0));
            stroke_rr(&mut self.cv.frame, bx + 0.5, y + 0.5, bwid - 1.0, bhgt - 1.0, 22.0 * k, 1.0 * k, WHITE, 0.11 * a);
            icon(&mut self.cv.frame, Icon::Download, bx + 38.0 * k, y + bhgt * 0.5, 24.0 * k, acc, a);
            let (head, body) = match &helper_state {
                Helper::Installing => ("Installing the helper…".to_string(), format!("{}%  ·  about 18 MB, one time only", self.helper_prog.load(Ordering::Relaxed))),
                Helper::Failed(e) => ("Couldn't install the helper".to_string(), e.chars().take(90).collect()),
                _ => ("One small download to enable playback".to_string(), "Search works already. Playback uses yt-dlp, fetched from its official release.".to_string()),
            };
            self.txt(&head, bx + 74.0 * k, y + 38.0 * k, 16.0 * k, true, WHITE, a, Some(bwid - 270.0 * k));
            self.txt(&body, bx + 74.0 * k, y + 62.0 * k, 12.5 * k, false, WHITE, 0.55 * a, Some(bwid - 270.0 * k));
            if helper_state == Helper::Installing {
                let p = self.helper_prog.load(Ordering::Relaxed) as f32 / 100.0;
                let (tx, tw) = (bx + bwid - 190.0 * k, 150.0 * k);
                fill_rr(&mut self.cv.frame, tx, y + bhgt * 0.5 - 2.5 * k, tw, 5.0 * k, 2.5 * k, WHITE, 0.15 * a);
                fill_rr(&mut self.cv.frame, tx, y + bhgt * 0.5 - 2.5 * k, (tw * p).max(5.0 * k), 5.0 * k, 2.5 * k, acc, a);
            } else {
                let label = if matches!(helper_state, Helper::Failed(_)) { "Try again" } else { "Install helper" };
                self.pill_btn(ID_HELPER, bx + bwid - 200.0 * k, y + (bhgt - 42.0 * k) * 0.5, 168.0 * k, 42.0 * k, label, Some(Icon::Download), true, a, on);
            }
            y += bhgt + 24.0 * k;
            total += bhgt + 24.0 * k;
        }

        // chips
        if self.yt.is_empty() && self.ystatus != YStatus::Searching {
            self.eyebrow("Start with a mood", x + 1.0 * k, y + 14.0 * k, a);
            y += 30.0 * k;
            let mut cx = x;
            let mut cy = y;
            let ch = 40.0 * k;
            for (i, (label, _)) in CHIPS.iter().enumerate() {
                let cwid = self.cv.fonts.measure(label, 14.0 * k, true) + 40.0 * k;
                if cx + cwid > x + cw.min(820.0 * k) {
                    cx = x;
                    cy += ch + 12.0 * k;
                }
                let id = ID_CHIP + i as u32;
                let hv = self.hov(id);
                let pr = self.prs(id);
                let e = ease_out_cubic((self.page_t - 0.04 * i as f32) / 0.4);
                let al = a * e;
                let g = (hv * 1.5 - pr * 2.0) * k;
                fill_rr(&mut self.cv.frame, cx - g, cy - g + (1.0 - e) * 10.0 * k, cwid + 2.0 * g, ch + 2.0 * g, ch * 0.5, WHITE, (0.055 + 0.08 * hv) * al);
                stroke_rr(&mut self.cv.frame, cx - g + 0.5, cy - g + 0.5 + (1.0 - e) * 10.0 * k, cwid + 2.0 * g - 1.0, ch + 2.0 * g - 1.0, ch * 0.5, 1.0 * k, WHITE, (0.11 + 0.10 * hv) * al);
                self.txt(label, cx + 20.0 * k, cy + ch * 0.5 + 5.0 * k + (1.0 - e) * 10.0 * k, 14.0 * k, true, WHITE, (0.80 + 0.2 * hv) * al, None);
                if on {
                    self.hit(id, cx, cy, cwid, ch);
                }
                cx += cwid + 12.0 * k;
            }
            total += 30.0 * k + (cy - y) + ch + 24.0 * k;
            y = cy + ch + 24.0 * k;
        }

        match self.ystatus.clone() {
            YStatus::Searching => {
                for i in 0..6 {
                    let ry = y + i as f32 * 62.0 * k;
                    let sh = 0.5 + 0.5 * (self.time * 3.0 - i as f32 * 0.5).sin();
                    fill_rr(&mut self.cv.frame, x + 4.0 * k, ry + 8.0 * k, 46.0 * k, 46.0 * k, 10.0 * k, WHITE, (0.04 + 0.03 * sh) * a);
                    fill_rr(&mut self.cv.frame, x + 66.0 * k, ry + 17.0 * k, (200.0 + 40.0 * (i % 3) as f32) * k, 12.0 * k, 6.0 * k, WHITE, (0.06 + 0.04 * sh) * a);
                    fill_rr(&mut self.cv.frame, x + 66.0 * k, ry + 38.0 * k, 120.0 * k, 9.0 * k, 4.5 * k, WHITE, (0.04 + 0.03 * sh) * a);
                }
                total += 6.0 * 62.0 * k;
            }
            YStatus::Empty => {
                self.txt("No songs found. Try different words.", x, y + 20.0 * k, 15.5 * k, false, WHITE, 0.5 * a, None);
                total += 40.0 * k;
            }
            YStatus::Error(e) => {
                self.txt("Couldn't reach YouTube Music", x, y + 22.0 * k, 17.0 * k, true, WHITE, a, None);
                self.txt(&e, x, y + 46.0 * k, 13.5 * k, false, WHITE, 0.5 * a, Some(cw));
                self.pill_btn(ID_GO_SEARCH, x, y + 66.0 * k, 130.0 * k, 42.0 * k, "Retry", Some(Icon::Refresh), false, a, on);
                total += 120.0 * k;
            }
            YStatus::Idle => {
                if !self.yt.is_empty() {
                    let head = format!("Results for “{}”", self.ylast);
                    self.section(&head, x, y, a);
                    y += 44.0 * k;
                    total += 44.0 * k;
                    total += self.yt_rows(x, y, cw, a, on);
                }
            }
        }
        total
    }

    // ───────────────────────── rows ─────────────────────────

    fn local_rows(&mut self, idxs: &[usize], x: f32, y: f32, w: f32, a: f32, active: bool) -> f32 {
        let k = self.k;
        let rh = 62.0 * k;
        let (first, last) = self.visible_range(y, rh, idxs.len());
        for n in first..last {
            let i = idxs[n];
            let t = &self.lib[i];
            let rd = RowData { title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), dur: t.dur, playing: Some(i) == self.cur && self.ytrack.is_none(), art: ArtRef::Local(i) };
            self.draw_row(n, y + n as f32 * rh, x, w, a, active, ID_ROW + i as u32, &rd);
        }
        idxs.len() as f32 * rh
    }

    fn yt_rows(&mut self, x: f32, y: f32, w: f32, a: f32, active: bool) -> f32 {
        let k = self.k;
        let rh = 62.0 * k;
        let n_all = self.yt.len();
        let (first, last) = self.visible_range(y, rh, n_all);
        for n in first..last {
            let t = self.yt[n].clone();
            let playing = self.ytrack.as_ref().map_or(false, |c| c.id == t.id);
            let rd = RowData { title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), dur: t.dur, playing, art: ArtRef::Yt(t) };
            self.draw_row(n, y + n as f32 * rh, x, w, a, active, ID_YROW + n as u32, &rd);
        }
        n_all as f32 * rh
    }

    fn visible_range(&self, y: f32, rh: f32, len: usize) -> (usize, usize) {
        let first = (((0.0 - y) / rh).floor().max(0.0)) as usize;
        let last = ((((self.h as f32) - y) / rh).ceil().max(0.0) as usize + 1).min(len);
        (first.min(len), last)
    }

    fn draw_row(&mut self, n: usize, ry: f32, x: f32, w: f32, a: f32, active: bool, id: u32, rd: &RowData) {
        let k = self.k;
        let rh = 62.0 * k;
        let acc = self.accent();
        let hv = self.hov(id);
        let pr = self.prs(id);
        let e = ease_out_cubic((self.page_t - 0.03 * (n.min(14) as f32)) / 0.45);
        let (ya, aa) = (ry + (1.0 - e) * 16.0 * k, a * e);
        let playing = rd.playing;
        if hv > 0.01 || playing {
            let bg = if playing { acc } else { WHITE };
            fill_rr(&mut self.cv.frame, x - 10.0 * k, ya + 3.0 * k + pr * 1.5 * k, w + 20.0 * k, rh - 6.0 * k - pr * 3.0 * k, 15.0 * k, bg, (0.08 * hv + if playing { 0.10 } else { 0.0 }) * aa);
        }
        if playing {
            fill_rr(&mut self.cv.frame, x - 10.0 * k, ya + rh * 0.5 - 11.0 * k, 3.0 * k, 22.0 * k, 1.5 * k, acc, aa);
        } else if hv < 0.05 {
            fill_rr(&mut self.cv.frame, x + 66.0 * k, ya + rh - 0.5, w - 66.0 * k, 1.0, 0.0, WHITE, 0.05 * aa);
        }
        let ts = 46.0 * k * (1.0 - 0.05 * pr);
        let (tx, ty) = (x + 4.0 * k + (46.0 * k - ts) * 0.5, ya + (rh - ts) * 0.5);
        match &rd.art {
            ArtRef::Local(i) => self.cover(Some(*i), tx, ty, ts, ts, 10.0 * k, aa, false),
            ArtRef::Yt(t) => self.cover_yt(t, tx, ty, ts, ts, 10.0 * k, aa),
        }
        if playing {
            fill_rr(&mut self.cv.frame, tx, ty, ts, ts, 10.0 * k, [0.0, 0.0, 0.0], 0.48 * aa);
            for j in 0..3 {
                let amp = 0.22 + 0.78 * (self.time * (3.2 + j as f32 * 1.4) + j as f32 * 1.7).sin().abs() * self.eq.x.clamp(0.0, 1.0);
                let bh = ts * 0.5 * amp;
                fill_rr(&mut self.cv.frame, tx + ts * 0.5 + (j as f32 - 1.0) * 7.0 * k - 2.0 * k, ty + ts * 0.5 + ts * 0.25 - bh, 4.0 * k, bh, 2.0 * k, WHITE, aa);
            }
        } else if hv > 0.02 {
            fill_rr(&mut self.cv.frame, tx, ty, ts, ts, 10.0 * k, [0.0, 0.0, 0.0], 0.45 * hv * aa);
            icon(&mut self.cv.frame, Icon::Play, tx + ts * 0.5, ty + ts * 0.5, 20.0 * k, WHITE, hv * aa);
        }
        let dur_s = if rd.dur > 0.5 { fmt_time(rd.dur) } else { String::new() };
        let dw = self.cv.fonts.measure(&dur_s, 13.0 * k, false);
        let wide = w > 820.0 * k;
        let album_w = if wide { w * 0.24 } else { 0.0 };
        let durw = 60.0 * k;
        let text_w = (w - 74.0 * k - dw - 28.0 * k - album_w - if wide { 24.0 * k } else { 0.0 }).max(40.0);
        let tcol = if playing { acc } else { WHITE };
        self.txt(&rd.title, x + 66.0 * k, ya + 27.0 * k, 15.5 * k, true, tcol, aa, Some(text_w));
        self.txt(&rd.artist, x + 66.0 * k, ya + 47.0 * k, 12.5 * k, false, WHITE, 0.52 * aa, Some(text_w));
        if wide && !rd.album.is_empty() {
            self.txt(&rd.album, x + w - durw - 24.0 * k - album_w, ya + 36.0 * k, 13.0 * k, false, WHITE, 0.42 * aa, Some(album_w));
        }
        self.txt(&dur_s, x + w - dw - 4.0 * k, ya + 36.0 * k, 13.0 * k, false, WHITE, 0.45 * aa, None);
        if active {
            self.hit(id, x - 10.0 * k, ry, w + 20.0 * k, rh);
        }
    }
}
