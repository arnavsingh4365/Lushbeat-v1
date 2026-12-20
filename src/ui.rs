//! Application state, playback control and input handling.
//! Rendering lives in `ui/chrome.rs` (background, sidebar, player) and `ui/pages.rs` (pages).
mod chrome;
mod pages;
mod settings_page;

use crate::anim::*;
use crate::audio::{Fx, Player};
use crate::settings::{self, Settings, BANDS};
use crate::draw::*;
use crate::glass::Glass;
use crate::library::*;
use crate::text::Fonts;
use crate::yt::{self, YtTrack};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use tiny_skia::*;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

const ID_NAV: u32 = 1; // 1..=4
const ID_PLAY: u32 = 10;
const ID_NEXT: u32 = 11;
const ID_PREV: u32 = 12;
const ID_EXPAND: u32 = 13;
const ID_CLOSE: u32 = 14;
const ID_SEEK: u32 = 15;
const ID_VOL: u32 = 16;
const ID_ADD: u32 = 17;
const ID_NPSEEK: u32 = 18;
const ID_NPVOL: u32 = 19;
const ID_SHUF: u32 = 20;
const ID_REP: u32 = 21;
const ID_SEARCH: u32 = 22;
const ID_HELPER: u32 = 23;
const ID_OPEN_STREAM: u32 = 24;
const ID_HERO_PLAY: u32 = 25;
const ID_CLEAR: u32 = 26;
const ID_GO_SEARCH: u32 = 27;
const ID_SETTINGS: u32 = 5; // sidebar entry
const ID_EQ_ON: u32 = 30;
const ID_AUTOMIX: u32 = 31;
const ID_SIMILAR: u32 = 32;
const ID_LOSSLESS: u32 = 33;
const ID_HQ: u32 = 34;
const ID_BADGES: u32 = 35;
const ID_SIGNIN: u32 = 36;
const ID_SIGNOUT: u32 = 37;
const ID_EQ_RESET: u32 = 38;
const ID_PREAMP: u32 = 39;
const ID_FADE: u32 = 40;
const ID_REFRESH_PL: u32 = 41;
const ID_GO_SETTINGS: u32 = 42;
const ID_BAND: u32 = 2_000; // 10 vertical sliders
const ID_PRESET: u32 = 2_100;
const ID_PLAYLIST: u32 = 3_000;
const ID_RECENT: u32 = 4_000;
const ID_BLOCK: u32 = 99;
const ID_CHIP: u32 = 1_000;
const ID_ROW: u32 = 100_000;
const ID_CARD: u32 = 500_000;
const ID_YROW: u32 = 700_000;
const ID_UPNEXT: u32 = 900_000;

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const INK: [f32; 3] = [0.035, 0.035, 0.06];
const BASE: [f32; 3] = [0.026, 0.027, 0.042];

pub const CHIPS: [(&str, &str); 8] = [
    ("Top hits", "top hits this week"),
    ("Chill", "chill vibes"),
    ("Focus", "focus music"),
    ("Workout", "workout motivation"),
    ("Bollywood", "bollywood hits"),
    ("Punjabi", "punjabi hits"),
    ("Lo-fi", "lofi beats"),
    ("Throwback", "90s hits"),
];

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Home,
    Search,
    Library,
    Stream,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, PartialEq)]
enum YStatus {
    Idle,
    Searching,
    Empty,
    Error(String),
}

#[derive(Clone, PartialEq)]
enum PlState {
    Idle,
    Loading,
    Error(String),
}

enum AcctMsg {
    Name(Option<String>),
    Playlists(Result<Vec<yt::Playlist>, String>),
}

#[derive(Clone, PartialEq)]
enum Helper {
    Missing,
    Ready,
    Installing,
    Failed(String),
}

struct Hit {
    id: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

pub struct Canvas {
    pub frame: Pixmap,
    pub scene: Pixmap,
    pub small: Pixmap,
    pub fonts: Fonts,
    grain: Vec<i8>,
    /// Pre-rendered ambient background (refreshed a few times a second, not every frame).
    bg: Pixmap,
    bg_t: f32,
    bg_pal: Palette,
    /// Pre-rendered sidebar (glass + background behind it).
    side: Option<Vec<u8>>,
    np_cache: Option<Vec<u8>>,
    np_t: f32,
    shadows: HashMap<(u32, u32, u32, u32), Pixmap>,
}

enum Post {
    Text { s: String, x: f32, y: f32, px: f32, bold: bool, rgb: [f32; 3], a: f32, mw: Option<f32>, ls: f32 },
    Icon { k: Icon, cx: f32, cy: f32, s: f32, rgb: [f32; 3], a: f32 },
    Rect { x: f32, y: f32, w: f32, h: f32, r: f32, rgb: [f32; 3], a: f32 },
}

struct PGlass {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    g: Glass,
}

struct ArtMsg {
    gen: u32,
    big: Option<(Vec<u8>, Palette)>,
    small: Option<Vec<u8>>,
}

/// What the player bar needs to know about whatever is playing.
struct Now {
    title: String,
    artist: String,
    album: String,
    dur: f32,
    stream: bool,
}

pub struct App {
    pub w: u32,
    pub h: u32,
    pub k: f32,
    pub time: f32,
    pub cv: Canvas,

    pub lib: Vec<Track>,
    thumbs: Vec<Option<Pixmap>>,
    results: Vec<usize>,
    results_dirty: bool,
    pub query: String,

    page: Page,
    page_enter: Spring,
    page_t: f32,
    pill: Spring,
    np: Spring,
    play_sp: Spring,
    art_sc: Spring,
    title_fade: Spring,
    eq: Spring,
    toast_sp: Spring,
    scroll: f32,
    scroll_t: f32,
    scroll_max: f32,

    hv: HashMap<u32, Spring>,
    pr: HashMap<u32, Spring>,
    pub mouse: (f32, f32),
    pub hover: Option<u32>,
    down: Option<u32>,
    hits: Vec<Hit>,
    sliders: HashMap<u32, (f32, f32)>,
    vsliders: HashMap<u32, (f32, f32)>,
    drag: Option<u32>,
    drag_frac: f32,
    post: Vec<Post>,
    pglass: Vec<PGlass>,

    pub cur: Option<usize>,
    pub player: Option<Player>,
    pub playing: bool,
    pub volume: f32,
    shuffle: bool,
    repeat: Repeat,
    rng: u64,
    demo: bool,
    demo_pos: f32,
    art_big: Option<Pixmap>,
    art_small: Option<Pixmap>,
    art_gen: u32,
    art_rx: Option<Receiver<ArtMsg>>,
    pal: Palette,
    pal_t: Palette,
    lyrics: Vec<(f32, String)>,
    lyric_active: f32,
    lyr_rx: Option<Receiver<(u32, Vec<(f32, String)>)>>,

    folders: Vec<PathBuf>,
    scan_rx: Option<Receiver<Vec<Track>>>,
    scan_progress: Arc<AtomicUsize>,
    scanning: bool,
    thumb_rx: Option<Receiver<Thumb>>,

    // ── streaming ──
    yq: String,
    ylast: String,
    yt: Vec<YtTrack>,
    yt_thumbs: HashMap<String, Pixmap>,
    ystatus: YStatus,
    ysearch_gen: u32,
    ysearch_rx: Option<Receiver<(u32, Result<Vec<YtTrack>, String>)>>,
    ythumb_tx: Sender<(u32, String, Vec<u8>)>,
    ythumb_rx: Receiver<(u32, String, Vec<u8>)>,
    ytrack: Option<YtTrack>,
    yqueue: Vec<YtTrack>,
    yq_idx: usize,
    ybuf: bool,
    play_gen: u32,
    play_rx: Option<Receiver<(u32, Result<yt::Resolved, String>)>>,
    ytdlp: Option<PathBuf>,
    helper: Helper,
    helper_rx: Option<Receiver<Result<PathBuf, String>>>,
    helper_prog: Arc<AtomicU32>,
    toast: Option<(String, f32)>,
    /// Seconds of full-rate redraws left after the last input.
    awake: f32,
    last_draw: f32,

    // ── settings / audio ──
    pub set: Settings,
    fx: Arc<Fx>,
    swv: HashMap<u32, Spring>,
    fmt_info: (String, bool),
    xf_started: bool,
    xf_swap: bool,
    next_pick: Option<Option<usize>>,
    pre: Option<(String, yt::Resolved)>,
    pre_rx: Option<Receiver<(String, Result<yt::Resolved, String>)>>,
    pre_tried: bool,
    radio_rx: Option<Receiver<(u32, Result<Vec<YtTrack>, String>)>>,

    // ── account ──
    auth: Option<yt::Auth>,
    account: Option<String>,
    playlists: Vec<yt::Playlist>,
    pl_state: PlState,
    acct_rx: Option<Receiver<AcctMsg>>,
    pl_thumbs: HashMap<String, Pixmap>,
    plthumb_tx: Sender<(String, Vec<u8>)>,
    plthumb_rx: Receiver<(String, Vec<u8>)>,
    recent: Vec<YtTrack>,
    ylabel: String,
}

const DEFAULT_PAL: Palette = [[0.42, 0.34, 0.95], [0.12, 0.62, 0.80], [0.90, 0.30, 0.55]];

fn seed_of(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

fn fmt_time(s: f32) -> String {
    let s = s.max(0.0) as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn wrap(fonts: &mut Fonts, s: &str, px: f32, bold: bool, maxw: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && fonts.measure(&trial, px, bold) > maxw {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = trial;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

fn make_grain() -> Vec<i8> {
    let mut v = Vec::with_capacity(256 * 256);
    let mut x: u32 = 0x9E3779B9;
    for _ in 0..256 * 256 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        // roughly triangular distribution in -3..=3
        let a = (x & 0xff) as i32 % 4;
        let b = ((x >> 8) & 0xff) as i32 % 4;
        v.push((a + b - 3) as i8);
    }
    v
}

impl App {
    fn blank(w: u32, h: u32, k: f32) -> App {
        let (w, h) = (w.max(320), h.max(240));
        let (ttx, trx) = mpsc::channel();
        let (pltx, plrx) = mpsc::channel();
        App {
            w,
            h,
            k,
            time: 0.0,
            cv: Canvas {
                frame: Pixmap::new(w, h).unwrap(),
                scene: Pixmap::new(w, h).unwrap(),
                small: Pixmap::new((w + 3) / 4, (h + 3) / 4).unwrap(),
                fonts: Fonts::new(),
                grain: make_grain(),
                bg: Pixmap::new(w, h).unwrap(),
                bg_t: -10.0,
                bg_pal: DEFAULT_PAL,
                side: None,
                np_cache: None,
                np_t: 0.0,
                shadows: HashMap::new(),
            },
            lib: Vec::new(),
            thumbs: Vec::new(),
            results: Vec::new(),
            results_dirty: true,
            query: String::new(),
            page: Page::Home,
            page_enter: Spring::tuned(1.0, 150.0, 20.0),
            page_t: 10.0,
            pill: Spring::tuned(0.0, 320.0, 26.0),
            np: Spring::tuned(0.0, 150.0, 19.0),
            play_sp: Spring::tuned(0.0, 260.0, 24.0),
            art_sc: Spring::tuned(0.0, 120.0, 12.0),
            title_fade: Spring::tuned(1.0, 120.0, 18.0),
            eq: Spring::tuned(0.0, 80.0, 14.0),
            toast_sp: Spring::tuned(0.0, 240.0, 22.0),
            scroll: 0.0,
            scroll_t: 0.0,
            scroll_max: 0.0,
            hv: HashMap::new(),
            pr: HashMap::new(),
            mouse: (-1.0, -1.0),
            hover: None,
            down: None,
            hits: Vec::new(),
            sliders: HashMap::new(),
            vsliders: HashMap::new(),
            drag: None,
            drag_frac: 0.0,
            post: Vec::new(),
            pglass: Vec::new(),
            cur: None,
            player: None,
            playing: false,
            volume: 0.8,
            shuffle: false,
            repeat: Repeat::All,
            rng: 0x2545F4914F6CDD1D,
            demo: false,
            demo_pos: 0.0,
            art_big: None,
            art_small: None,
            art_gen: 0,
            art_rx: None,
            pal: DEFAULT_PAL,
            pal_t: DEFAULT_PAL,
            lyrics: Vec::new(),
            lyric_active: 0.0,
            lyr_rx: None,
            folders: Vec::new(),
            scan_rx: None,
            scan_progress: Arc::new(AtomicUsize::new(0)),
            scanning: false,
            thumb_rx: None,
            yq: String::new(),
            ylast: String::new(),
            yt: Vec::new(),
            yt_thumbs: HashMap::new(),
            ystatus: YStatus::Idle,
            ysearch_gen: 0,
            ysearch_rx: None,
            ythumb_tx: ttx,
            ythumb_rx: trx,
            ytrack: None,
            yqueue: Vec::new(),
            yq_idx: 0,
            ybuf: false,
            play_gen: 0,
            play_rx: None,
            ytdlp: None,
            helper: Helper::Missing,
            helper_rx: None,
            helper_prog: Arc::new(AtomicU32::new(0)),
            toast: None,
            awake: 1.0,
            last_draw: 0.0,
            set: Settings::default(),
            fx: Fx::new(),
            swv: HashMap::new(),
            fmt_info: (String::new(), false),
            xf_started: false,
            xf_swap: false,
            next_pick: None,
            pre: None,
            pre_rx: None,
            pre_tried: false,
            radio_rx: None,
            auth: None,
            account: None,
            playlists: Vec::new(),
            pl_state: PlState::Idle,
            acct_rx: None,
            pl_thumbs: HashMap::new(),
            plthumb_tx: pltx,
            plthumb_rx: plrx,
            recent: Vec::new(),
            ylabel: String::new(),
        }
    }

    pub fn new(w: u32, h: u32, k: f32) -> App {
        let mut a = App::blank(w, h, k);
        let cfg = settings::load();
        a.folders = cfg.folders;
        a.volume = cfg.volume;
        a.set = cfg.set;
        a.apply_settings(false);
        a.player = Some(Player::new(cfg.volume, a.fx.clone()));
        a.recent = load_recent();
        {
            let items: Vec<(String, String)> = a.recent.iter().map(|t| (t.id.clone(), t.art_url.clone())).collect();
            let ttx = a.plthumb_tx.clone();
            std::thread::spawn(move || {
                for (id, url) in items {
                    if let Some(rgba) = yt::fetch_thumb(&url, 128) {
                        if ttx.send((id, rgba)).is_err() {
                            return;
                        }
                    }
                }
            });
        }
        a.auth = yt::load_auth();
        if a.auth.is_some() {
            a.fetch_account();
        }
        a.ytdlp = yt::find_ytdlp();
        a.helper = if a.ytdlp.is_some() { Helper::Ready } else { Helper::Missing };
        a.rng ^= std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        a.start_scan();
        a
    }

    /// Fake library + a "playing" state, used for headless screenshots.
    pub fn demo(w: u32, h: u32, k: f32) -> App {
        let mut a = App::blank(w, h, k);
        a.demo = true;
        a.helper = Helper::Ready;
        let names = [
            ("Midnight Static", "Nova Harbor", "Glass Hours"),
            ("Paper Lanterns", "Nova Harbor", "Glass Hours"),
            ("Slow Orbit", "The Velvet Engines", "Daylight Machines"),
            ("Afterimage", "The Velvet Engines", "Daylight Machines"),
            ("Saltwater Mile", "Mira Okafor", "Low Tide Letters"),
            ("Neon Parade", "Mira Okafor", "Low Tide Letters"),
            ("Quiet Frequencies", "Juniper & Moss", "Field Notes"),
            ("Cartography of Rain", "Juniper & Moss", "Field Notes"),
            ("Golden Static", "Lumen Choir", "Halo Season"),
            ("Tin Roof Summer", "Lumen Choir", "Halo Season"),
            ("Drifting Compass", "Kaito Rivera", "Ten Windows"),
            ("Overexposed", "Kaito Rivera", "Ten Windows"),
            ("Blue Hour Radio", "Sable Coast", "Night Swim"),
            ("Satellite Lullaby", "Sable Coast", "Night Swim"),
        ];
        for (i, (t, ar, al)) in names.iter().enumerate() {
            a.lib.push(Track {
                path: PathBuf::from(format!("demo{i}.flac")),
                title: t.to_string(),
                artist: ar.to_string(),
                album: al.to_string(),
                dur: 150.0 + (i as f32 * 17.0) % 120.0,
            });
            let (pix, _) = gen_art(seed_of(t), 128);
            a.thumbs.push(Some(pix));
        }
        a.results_dirty = true;
        a
    }

    pub fn resize(&mut self, w: u32, h: u32, k: f32) {
        let (w, h) = (w.max(320), h.max(240));
        if (w, h) == (self.w, self.h) && (k - self.k).abs() < 1e-3 {
            return;
        }
        self.w = w;
        self.h = h;
        self.k = k;
        self.cv.frame = Pixmap::new(w, h).unwrap();
        self.cv.scene = Pixmap::new(w, h).unwrap();
        self.cv.small = Pixmap::new((w + 3) / 4, (h + 3) / 4).unwrap();
        self.cv.bg = Pixmap::new(w, h).unwrap();
        self.cv.bg_t = -10.0;
        self.cv.side = None;
        self.cv.shadows.clear();
        self.awake = 0.8;
    }

    // ───────────────────────── small state helpers ─────────────────────────

    fn rand(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 16) as u32
    }

    fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), 5.0));
    }

    fn has_track(&self) -> bool {
        self.cur.is_some() || self.ytrack.is_some()
    }

    fn now(&self) -> Option<Now> {
        if let Some(t) = &self.ytrack {
            return Some(Now { title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), dur: t.dur, stream: true });
        }
        self.cur
            .and_then(|i| self.lib.get(i))
            .map(|t| Now { title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), dur: t.dur, stream: false })
    }

    /// True while a stream is being resolved / connected / filled.
    fn buffering(&self) -> bool {
        self.ytrack.is_some() && self.ybuf
    }

    fn typing(&self) -> bool {
        (self.page == Page::Search || self.page == Page::Stream) && self.np.x < 0.5
    }

    // ───────────────────────── library / playback ─────────────────────────

    fn start_scan(&mut self) {
        let (tx, rx) = mpsc::channel();
        let folders = self.folders.clone();
        let prog = self.scan_progress.clone();
        prog.store(0, Ordering::Relaxed);
        std::thread::spawn(move || {
            let v = scan(folders, prog);
            let _ = tx.send(v);
        });
        self.scan_rx = Some(rx);
        self.scanning = true;
    }

    fn start_thumbs(&mut self) {
        let paths: Vec<PathBuf> = self.lib.iter().map(|t| t.path.clone()).collect();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (idx, p) in paths.iter().enumerate() {
                if let Some((rgba, _)) = load_art(p, 96) {
                    if tx.send(Thumb { idx, rgba, size: 96 }).is_err() {
                        return;
                    }
                }
            }
        });
        self.thumb_rx = Some(rx);
    }

    pub fn save_all(&self) {
        if !self.demo {
            settings::save(&self.folders, self.volume, &self.set);
        }
    }

    /// Pushes the settings into the audio engine and the scanner switches.
    fn apply_settings(&mut self, rescan: bool) {
        self.fx.apply(&self.set);
        let before = LOSSLESS_ON.swap(self.set.lossless, Ordering::Relaxed);
        if rescan && before != self.set.lossless {
            self.start_scan();
        }
    }

    fn setting_changed(&mut self) {
        self.apply_settings(true);
        self.save_all();
    }

    fn fetch_account(&mut self) {
        let Some(auth) = self.auth.clone() else { return };
        self.pl_state = PlState::Loading;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(AcctMsg::Name(yt::account_name(&auth)));
            let _ = tx.send(AcctMsg::Playlists(yt::library_playlists(&auth)));
        });
        self.acct_rx = Some(rx);
    }

    fn sign_in(&mut self) {
        let Some(f) = rfd::FileDialog::new().set_title("Choose your exported cookies.txt").add_filter("cookies.txt", &["txt"]).pick_file() else { return };
        match yt::import_cookies(&f) {
            Ok(a) => {
                self.auth = Some(a);
                self.account = None;
                self.playlists.clear();
                self.toast("Signed in. Loading your playlists…");
                self.fetch_account();
            }
            Err(e) => self.toast(format!("Couldn't sign in: {e}")),
        }
    }

    fn sign_out(&mut self) {
        yt::sign_out();
        self.auth = None;
        self.account = None;
        self.playlists.clear();
        self.pl_thumbs.clear();
        self.pl_state = PlState::Idle;
        self.toast("Signed out. Your cookies were deleted from this computer.");
    }

    fn open_playlist(&mut self, i: usize) {
        let Some(pl) = self.playlists.get(i).cloned() else { return };
        let Some(auth) = self.auth.clone() else { return };
        self.go(Page::Stream);
        self.ysearch_gen += 1;
        let g = self.ysearch_gen;
        self.ystatus = YStatus::Searching;
        self.ylast = pl.title.clone();
        self.ylabel = pl.title.clone();
        self.yt.clear();
        self.scroll = 0.0;
        self.scroll_t = 0.0;
        self.page_t = 0.0;
        let exe = self.ytdlp.clone();
        let (tx, rx) = mpsc::channel();
        let ttx = self.ythumb_tx.clone();
        std::thread::spawn(move || {
            let res = yt::playlist_tracks(&auth, &pl.id, exe.as_deref());
            if let Ok(v) = &res {
                let list: Arc<Vec<(String, String)>> = Arc::new(v.iter().take(120).map(|t| (t.id.clone(), t.art_url.clone())).collect());
                let next = Arc::new(AtomicUsize::new(0));
                for _ in 0..4 {
                    let (list, next, ttx) = (list.clone(), next.clone(), ttx.clone());
                    std::thread::spawn(move || loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((id, url)) = list.get(i) else { break };
                        if let Some(rgba) = yt::fetch_thumb(url, 128) {
                            if ttx.send((g, id.clone(), rgba)).is_err() {
                                break;
                            }
                        }
                    });
                }
            }
            let _ = tx.send((g, res));
        });
        self.ysearch_rx = Some(rx);
    }

    fn remember_recent(&mut self, t: &YtTrack) {
        self.recent.retain(|r| r.id != t.id);
        self.recent.insert(0, t.clone());
        self.recent.truncate(12);
        if !self.demo {
            save_recent(&self.recent);
        }
    }

    // ───────────────────────── automix ─────────────────────────

    /// Crossfades into the next song shortly before the current one ends.
    fn automix_tick(&mut self) {
        if let Some(p) = &self.player {
            p.tick();
        }
        if let Some(rx) = &self.pre_rx {
            if let Ok((id, res)) = rx.try_recv() {
                self.pre_rx = None;
                if let Ok(r) = res {
                    self.pre = Some((id, r));
                }
            }
        }
        if !self.set.automix || self.player.is_none() || !self.playing || self.buffering() || self.repeat == Repeat::One || self.xf_started {
            return;
        }
        let fade = self.set.fade;
        let dur = self.dur();
        if dur < fade * 2.0 + 4.0 {
            return;
        }
        let rem = dur - self.pos();
        if rem > fade + 14.0 {
            return;
        }
        if self.next_pick.is_none() {
            let pick = if self.ytrack.is_some() {
                let (l, c) = (self.yqueue.len(), self.yq_idx);
                self.step(l, c, 1, true)
            } else if let Some(c) = self.cur {
                let l = self.lib.len();
                self.step(l, c, 1, true)
            } else {
                None
            };
            self.next_pick = Some(pick);
        }
        let Some(Some(n)) = self.next_pick else { return };
        let yt_mode = self.ytrack.is_some();
        if yt_mode {
            // resolve the next stream early so the fade-in starts instantly
            if self.pre.is_none() && self.pre_rx.is_none() && !self.pre_tried {
                if let Some(exe) = self.ytdlp.clone() {
                    self.pre_tried = true;
                    let id = self.yqueue[n].id.clone();
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let r = yt::resolve(&exe, &id);
                        let _ = tx.send((id, r));
                    });
                    self.pre_rx = Some(rx);
                }
            }
            if !matches!(&self.pre, Some((id, _)) if *id == self.yqueue[n].id) {
                return; // not ready: fall back to a normal track change
            }
        }
        if rem <= fade + 0.05 {
            self.xf_swap = true;
            if yt_mode {
                let l = self.yqueue.clone();
                self.play_yt(l, n);
            } else {
                self.play_idx(n);
            }
            self.xf_started = true;
        }
    }

    /// Queue ran out: ask YouTube Music for similar songs and keep going.
    fn start_radio(&mut self) {
        let Some(t) = self.ytrack.clone() else {
            self.stop_at_end();
            return;
        };
        if self.ytdlp.is_none() {
            self.stop_at_end();
            return;
        }
        let g = self.play_gen;
        let auth = self.auth.clone();
        let exe = self.ytdlp.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut r = yt::radio(&t.id, auth.as_ref());
            if matches!(&r, Ok(v) if v.len() < 2) || r.is_err() {
                r = yt::search(&format!("{} songs", t.artist), exe.as_deref());
            }
            let _ = tx.send((g, r));
        });
        self.radio_rx = Some(rx);
        self.ybuf = true;
        self.toast("Automix: finding similar songs…");
    }

    fn begin_track(&mut self) {
        self.xf_started = false;
        self.fmt_info = (String::new(), false);
        self.next_pick = None;
        self.pre_tried = false;
        self.title_fade.snap(0.0);
        self.title_fade.set(1.0);
        self.lyric_active = 0.0;
        self.lyrics.clear();
        self.lyr_rx = None;
        self.art_small = None;
        self.art_gen += 1;
    }

    pub fn play_idx(&mut self, i: usize) {
        if i >= self.lib.len() {
            return;
        }
        self.begin_track();
        self.cur = Some(i);
        self.ytrack = None;
        self.ybuf = false;
        self.play_gen += 1; // drop any stream that is still resolving
        self.play_rx = None;
        let path = self.lib[i].path.clone();
        let xf = std::mem::take(&mut self.xf_swap);
        if let Some(p) = &self.player {
            if xf {
                p.crossfade_swap();
            }
            p.load(&path);
        }
        self.playing = true;
        self.lyrics = find_lyrics(&path);
        let gen = self.art_gen;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ArtMsg { gen, big: load_art(&path, 720), small: None });
        });
        self.art_rx = Some(rx);
    }

    /// Plays `list[idx]` from YouTube Music and keeps `list` as the queue.
    fn play_yt(&mut self, list: Vec<YtTrack>, idx: usize) {
        if idx >= list.len() {
            return;
        }
        if self.ytdlp.is_none() {
            self.ytdlp = yt::find_ytdlp();
            if self.ytdlp.is_some() {
                self.helper = Helper::Ready;
            }
        }
        let Some(exe) = self.ytdlp.clone() else {
            self.toast("Playback needs the small helper. Install it on the YouTube Music page.");
            self.go(Page::Stream);
            return;
        };
        let t = list[idx].clone();
        let pre = self.pre.take().filter(|(id, _)| *id == t.id).map(|(_, r)| r);
        self.pre_rx = None;
        let xf = std::mem::take(&mut self.xf_swap) && pre.is_some();
        self.yqueue = list;
        self.yq_idx = idx;
        self.remember_recent(&t);
        self.begin_track();
        self.cur = None;
        self.ytrack = Some(t.clone());
        self.ybuf = true;
        self.playing = true;
        self.play_gen += 1;
        let pg = self.play_gen;
        if let Some(p) = &self.player {
            if xf {
                p.crossfade_swap();
            }
            p.begin_stream();
        }
        if let Some(r) = pre {
            // already resolved while the previous song was playing
            if let Some(p) = &self.player {
                p.load_stream(r.url, r.headers);
            }
            self.play_rx = None;
        } else {
            let (tx, rx) = mpsc::channel();
            let id = t.id.clone();
            std::thread::spawn(move || {
                let _ = tx.send((pg, yt::resolve(&exe, &id)));
            });
            self.play_rx = Some(rx);
        }
        // cover art + palette
        let gen = self.art_gen;
        let (atx, arx) = mpsc::channel();
        {
            let url = t.art_url.clone();
            std::thread::spawn(move || {
                let r = yt::fetch_art(&url, 720, 128);
                let _ = atx.send(match r {
                    Some((big, small, pal)) => ArtMsg { gen, big: Some((big, pal)), small: Some(small) },
                    None => ArtMsg { gen, big: None, small: None },
                });
            });
        }
        self.art_rx = Some(arx);
        // synced lyrics
        let (ltx, lrx) = mpsc::channel();
        {
            let (title, artist, album, dur) = (t.title.clone(), t.artist.clone(), t.album.clone(), t.dur);
            std::thread::spawn(move || {
                let _ = ltx.send((gen, yt::fetch_lyrics(&title, &artist, &album, dur)));
            });
        }
        self.lyr_rx = Some(lrx);
    }

    fn yt_search(&mut self, q: String) {
        let q = q.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.ysearch_gen += 1;
        let g = self.ysearch_gen;
        self.ystatus = YStatus::Searching;
        self.ylast = q.clone();
        self.yt.clear();
        if self.yt_thumbs.len() > 600 {
            self.yt_thumbs.clear();
        }
        self.scroll = 0.0;
        self.scroll_t = 0.0;
        self.page_t = 0.0;
        if self.ytdlp.is_none() {
            self.ytdlp = yt::find_ytdlp();
        }
        let exe = self.ytdlp.clone();
        let (tx, rx) = mpsc::channel();
        let ttx = self.ythumb_tx.clone();
        std::thread::spawn(move || {
            let res = yt::search(&q, exe.as_deref());
            if let Ok(v) = &res {
                let list: Arc<Vec<(String, String)>> = Arc::new(v.iter().map(|t| (t.id.clone(), t.art_url.clone())).collect());
                let next = Arc::new(AtomicUsize::new(0));
                for _ in 0..4 {
                    let (list, next, ttx) = (list.clone(), next.clone(), ttx.clone());
                    std::thread::spawn(move || loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((id, url)) = list.get(i) else { break };
                        if let Some(rgba) = yt::fetch_thumb(url, 128) {
                            if ttx.send((g, id.clone(), rgba)).is_err() {
                                break;
                            }
                        }
                    });
                }
            }
            let _ = tx.send((g, res));
        });
        self.ysearch_rx = Some(rx);
    }

    fn install_helper(&mut self) {
        if self.helper == Helper::Installing {
            return;
        }
        self.helper = Helper::Installing;
        self.helper_prog.store(0, Ordering::Relaxed);
        let prog = self.helper_prog.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(yt::install_ytdlp(prog));
        });
        self.helper_rx = Some(rx);
    }

    /// Next/previous index in a list of `len` items, honouring shuffle and repeat.
    /// `auto` is true when the previous track simply ended (so repeat-off should stop at the end).
    fn step(&mut self, len: usize, cur: usize, dir: i32, auto: bool) -> Option<usize> {
        if len == 0 {
            return None;
        }
        if self.shuffle && len > 1 && dir > 0 {
            loop {
                let n = self.rand() as usize % len;
                if n != cur {
                    return Some(n);
                }
            }
        }
        let n = cur as i32 + dir;
        if n >= 0 && (n as usize) < len {
            return Some(n as usize);
        }
        if auto && self.repeat == Repeat::Off {
            return None;
        }
        Some(if n < 0 { len - 1 } else { 0 })
    }

    fn advance(&mut self, dir: i32, auto: bool) {
        if auto && self.repeat == Repeat::One {
            if self.ytrack.is_some() {
                let (l, i) = (self.yqueue.clone(), self.yq_idx);
                self.play_yt(l, i);
            } else if let Some(i) = self.cur {
                self.play_idx(i);
            }
            return;
        }
        if self.ytrack.is_some() {
            let n = self.step(self.yqueue.len(), self.yq_idx, dir, auto);
            match n {
                Some(n) => {
                    let l = self.yqueue.clone();
                    self.play_yt(l, n);
                }
                None if auto && self.set.autoplay_similar => self.start_radio(),
                None => self.stop_at_end(),
            }
            return;
        }
        let n = match self.cur {
            Some(c) => self.step(self.lib.len(), c, dir, auto),
            None if self.lib.is_empty() => None,
            None => Some(0),
        };
        match n {
            Some(n) => self.play_idx(n),
            None => self.stop_at_end(),
        }
    }

    fn stop_at_end(&mut self) {
        self.playing = false;
        self.ybuf = false;
        if let Some(p) = &self.player {
            p.set_paused(true);
        }
    }

    fn next(&mut self) {
        self.advance(1, false);
    }

    fn prev(&mut self) {
        if self.pos() > 3.0 {
            self.seek_to(0.0);
            return;
        }
        self.advance(-1, false);
    }

    fn toggle(&mut self) {
        if !self.has_track() {
            if !self.lib.is_empty() {
                self.play_idx(0);
            }
            return;
        }
        self.playing = !self.playing;
        if let Some(p) = &self.player {
            p.set_paused(!self.playing);
        }
    }

    fn seek_to(&mut self, s: f32) {
        if self.buffering() {
            return;
        }
        if let Some(p) = &self.player {
            p.seek(s as f64);
        }
        self.demo_pos = s;
    }

    fn pos(&self) -> f32 {
        match &self.player {
            Some(p) => p.position() as f32,
            None => self.demo_pos,
        }
    }

    fn dur(&self) -> f32 {
        let td = self.now().map_or(0.0, |n| n.dur);
        if td > 0.5 {
            return td;
        }
        self.player.as_ref().map_or(0.0, |p| p.duration() as f32)
    }

    fn add_folder(&mut self) {
        if let Some(f) = rfd::FileDialog::new().set_title("Add a music folder").pick_folder() {
            self.add_path(f);
        }
    }

    pub fn add_path(&mut self, p: PathBuf) {
        if !self.folders.contains(&p) {
            self.folders.push(p);
            self.save_all();
        }
        self.start_scan();
    }

    /// The tracks that will play after the current one (for the "Up next" panel).
    fn up_next(&self, n: usize) -> Vec<(String, String, Option<usize>, Option<String>)> {
        let mut out = Vec::new();
        if self.ytrack.is_some() {
            for (j, t) in self.yqueue.iter().enumerate().skip(self.yq_idx + 1).take(n) {
                out.push((t.title.clone(), t.artist.clone(), Some(j), Some(t.id.clone())));
            }
        } else if let Some(c) = self.cur {
            for j in (c + 1)..self.lib.len().min(c + 1 + n) {
                let t = &self.lib[j];
                out.push((t.title.clone(), t.artist.clone(), Some(j), None));
            }
        }
        out
    }

    // ───────────────────────── update ─────────────────────────

    pub fn update(&mut self, dt: f32) {
        self.time += dt;
        self.page_t += dt;
        self.page_enter.step(dt);
        self.pill.step(dt);
        self.np.step(dt);
        self.play_sp.step(dt);
        self.art_sc.step(dt);
        self.title_fade.step(dt);
        self.eq.step(dt);
        self.toast_sp.step(dt);
        let (hov, dn) = (self.hover, self.down);
        for (id, sp) in self.hv.iter_mut() {
            sp.set(if Some(*id) == hov { 1.0 } else { 0.0 });
            sp.step(dt);
        }
        for (id, sp) in self.pr.iter_mut() {
            sp.set(if Some(*id) == dn { 1.0 } else { 0.0 });
            sp.step(dt);
        }
        for sp in self.swv.values_mut() {
            sp.step(dt);
        }
        self.scroll = damp(self.scroll, self.scroll_t, 14.0, dt);
        for i in 0..3 {
            for c in 0..3 {
                self.pal[i][c] = damp(self.pal[i][c], self.pal_t[i][c], 2.2, dt);
            }
        }
        if let Some((_, t)) = self.toast.as_mut() {
            *t -= dt;
        }
        if matches!(self.toast, Some((_, t)) if t <= 0.0) {
            self.toast = None;
        }
        self.toast_sp.set(if self.toast.is_some() { 1.0 } else { 0.0 });

        // library scan
        let got = self.scan_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(v) = got {
            let cur_path = self.cur.and_then(|i| self.lib.get(i)).map(|t| t.path.clone());
            self.lib = v;
            self.thumbs = (0..self.lib.len()).map(|_| None).collect();
            self.cur = cur_path.and_then(|p| self.lib.iter().position(|t| t.path == p));
            self.scanning = false;
            self.scan_rx = None;
            self.results_dirty = true;
            self.start_thumbs();
        }
        for _ in 0..24 {
            let t = match self.thumb_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
                Some(t) => t,
                None => break,
            };
            if let Some(sz) = IntSize::from_wh(t.size, t.size) {
                if let Some(px) = Pixmap::from_vec(t.rgba, sz) {
                    if t.idx < self.thumbs.len() {
                        self.thumbs[t.idx] = Some(px);
                    }
                }
            }
        }

        // cover art for whatever is playing
        let art = self.art_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(m) = art {
            if m.gen == self.art_gen {
                match m.big {
                    Some((rgba, pal)) => {
                        let s = (rgba.len() as f32 / 4.0).sqrt() as u32;
                        self.art_big = IntSize::from_wh(s, s).and_then(|sz| Pixmap::from_vec(rgba, sz));
                        self.art_small = m.small.and_then(|d| {
                            let s = (d.len() as f32 / 4.0).sqrt() as u32;
                            IntSize::from_wh(s, s).and_then(|sz| Pixmap::from_vec(d, sz))
                        });
                        self.pal_t = pal;
                    }
                    None => {
                        self.art_big = None;
                        self.art_small = None;
                        let seed = self.now().map_or(1, |n| seed_of(&n.title));
                        self.pal_t = gen_art(seed, 8).1;
                    }
                }
            }
        }
        let lyr = self.lyr_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some((gen, l)) = lyr {
            if gen == self.art_gen {
                self.lyrics = l;
            }
        }

        // streaming: search results, thumbnails, helper install, resolved URLs
        let sr = self.ysearch_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some((g, res)) = sr {
            if g == self.ysearch_gen {
                self.ysearch_rx = None;
                match res {
                    Ok(v) if v.is_empty() => {
                        self.ystatus = YStatus::Empty;
                    }
                    Ok(v) => {
                        self.yt = v;
                        self.ystatus = YStatus::Idle;
                        self.page_t = 0.0;
                    }
                    Err(e) => self.ystatus = YStatus::Error(e),
                }
            }
        }
        for _ in 0..8 {
            let Ok((g, id, rgba)) = self.ythumb_rx.try_recv() else { break };
            if g != self.ysearch_gen {
                continue;
            }
            if let Some(sz) = IntSize::from_wh(128, 128) {
                if let Some(px) = Pixmap::from_vec(rgba, sz) {
                    self.yt_thumbs.insert(id, px);
                }
            }
        }
        let hr = self.helper_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(r) = hr {
            self.helper_rx = None;
            match r {
                Ok(p) => {
                    self.ytdlp = Some(p);
                    self.helper = Helper::Ready;
                    self.toast("Streaming helper is ready.");
                }
                Err(e) => {
                    self.helper = Helper::Failed(e.clone());
                    self.toast(format!("Couldn't install the helper: {e}"));
                }
            }
        }
        let pr = self.play_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some((g, res)) = pr {
            if g == self.play_gen {
                self.play_rx = None;
                match res {
                    Ok(r) => {
                        if let Some(p) = &self.player {
                            p.load_stream(r.url, r.headers);
                        }
                    }
                    Err(e) => {
                        self.toast(e);
                        self.ybuf = false;
                        self.stop_at_end();
                    }
                }
            }
        }
        let (perr, ploaded) = match &self.player {
            Some(p) => (p.take_error(), p.loaded()),
            None => (None, false),
        };
        if let Some(e) = perr {
            self.toast(format!("Couldn't open that stream ({e}). Updating the helper often fixes this."));
            self.ybuf = false;
            self.stop_at_end();
        }
        if self.ybuf && ploaded {
            self.ybuf = false;
        }

        // transport state
        let fin = self.player.as_ref().map_or(false, |p| p.take_finished());
        if self.player.is_some() {
            if let Some(p) = &self.player {
                if self.has_track() {
                    self.playing = !p.paused();
                }
            }
        } else if self.playing {
            self.demo_pos += dt;
        }
        if fin {
            self.advance(1, true);
        }
        self.automix_tick();
        let rr = self.radio_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some((g, res)) = rr {
            self.radio_rx = None;
            if g == self.play_gen {
                match res {
                    Ok(v) => {
                        let have: Vec<String> = self.yqueue.iter().map(|t| t.id.clone()).collect();
                        let fresh: Vec<YtTrack> = v.into_iter().filter(|t| !have.contains(&t.id)).collect();
                        if fresh.is_empty() {
                            self.ybuf = false;
                            self.stop_at_end();
                        } else {
                            let start = self.yqueue.len();
                            let mut l = self.yqueue.clone();
                            l.extend(fresh);
                            self.play_yt(l, start);
                        }
                    }
                    Err(_) => {
                        self.ybuf = false;
                        self.stop_at_end();
                    }
                }
            }
        }
        let am = self.acct_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(m) = am {
            match m {
                AcctMsg::Name(n) => self.account = n,
                AcctMsg::Playlists(r) => {
                    self.acct_rx = None;
                    match r {
                        Ok(v) => {
                            self.pl_state = PlState::Idle;
                            let ttx = self.plthumb_tx.clone();
                            let items: Vec<(String, String)> = v.iter().filter(|p| !p.art_url.is_empty()).map(|p| (p.id.clone(), p.art_url.clone())).collect();
                            std::thread::spawn(move || {
                                for (id, url) in items {
                                    if let Some(rgba) = yt::fetch_thumb(&url, 128) {
                                        if ttx.send((id, rgba)).is_err() {
                                            return;
                                        }
                                    }
                                }
                            });
                            self.playlists = v;
                        }
                        Err(e) => self.pl_state = PlState::Error(e),
                    }
                }
            }
        }
        while let Ok((id, rgba)) = self.plthumb_rx.try_recv() {
            if let Some(sz) = IntSize::from_wh(128, 128) {
                if let Some(px) = Pixmap::from_vec(rgba, sz) {
                    self.pl_thumbs.insert(id, px);
                }
            }
        }
        if let Some(p) = &self.player {
            if p.loaded() && self.fmt_info.0.is_empty() {
                self.fmt_info = p.format();
            }
        }
        self.play_sp.set(if self.playing { 1.0 } else { 0.0 });
        self.art_sc.set(if self.playing { 1.0 } else { 0.0 });
        self.eq.set(if self.playing && !self.buffering() { 1.0 } else { 0.0 });

        if self.results_dirty {
            self.results_dirty = false;
            let q = self.query.to_lowercase();
            self.results = if q.is_empty() {
                Vec::new()
            } else {
                self.lib
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| {
                        t.title.to_lowercase().contains(&q)
                            || t.artist.to_lowercase().contains(&q)
                            || t.album.to_lowercase().contains(&q)
                    })
                    .map(|(i, _)| i)
                    .take(300)
                    .collect()
            };
        }
        if !self.lyrics.is_empty() {
            let pos = self.pos() + 0.25;
            let idx = self.lyrics.partition_point(|(t, _)| *t <= pos) as f32 - 1.0;
            self.lyric_active = damp(self.lyric_active, idx.max(0.0), 6.5, dt);
        }
    }

    /// Faster frame pacing while something is actually animating.
    pub fn busy(&self) -> bool {
        self.np.x.fract().abs() > 0.001 && !self.np.settled()
            || !self.page_enter.settled()
            || self.page_t < 1.2
            || !self.pill.settled()
            || (self.scroll - self.scroll_t).abs() > 0.5
            || self.drag.is_some()
            || self.hv.values().any(|s| !s.settled())
            || self.pr.values().any(|s| !s.settled())
            || !self.play_sp.settled()
            || !self.title_fade.settled()
            || !self.toast_sp.settled()
            || self.swv.values().any(|s| !s.settled())
            || self.pl_state == PlState::Loading
            || self.toast.is_some()
            || self.buffering()
            || self.ystatus == YStatus::Searching
            || self.helper == Helper::Installing
            || self.np.x > 0.5
    }

    // ───────────────────────── input ─────────────────────────

    fn hit_at(&self, p: (f32, f32)) -> Option<u32> {
        for h in self.hits.iter().rev() {
            if p.0 >= h.x && p.0 <= h.x + h.w && p.1 >= h.y && p.1 <= h.y + h.h {
                return if h.id == ID_BLOCK { None } else { Some(h.id) };
            }
        }
        None
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        if let Some(id) = self.drag {
            self.drag_to(id, x, y);
        } else {
            self.hover = self.hit_at(self.mouse);
        }
    }

    fn drag_to(&mut self, id: u32, x: f32, y: f32) {
        if (ID_BAND..ID_BAND + BANDS as u32).contains(&id) {
            if let Some(&(sy, sh)) = self.vsliders.get(&id) {
                let f = ((y - sy) / sh).clamp(0.0, 1.0);
                let mut v = ((12.0 - 24.0 * f) * 2.0).round() / 2.0;
                if v.abs() < 0.6 {
                    v = 0.0;
                }
                self.set.eq[(id - ID_BAND) as usize] = v;
                self.set.eq_on = true;
                self.fx.apply(&self.set);
            }
            return;
        }
        if id == ID_PREAMP || id == ID_FADE {
            if let Some(&(sx, sw)) = self.sliders.get(&id) {
                let f = ((x - sx) / sw).clamp(0.0, 1.0);
                if id == ID_PREAMP {
                    let mut v = ((-12.0 + 24.0 * f) * 2.0).round() / 2.0;
                    if v.abs() < 0.6 {
                        v = 0.0;
                    }
                    self.set.preamp = v;
                } else {
                    self.set.fade = ((1.0 + 11.0 * f) * 2.0).round() / 2.0;
                }
                self.fx.apply(&self.set);
            }
            return;
        }
        if let Some(&(sx, sw)) = self.sliders.get(&id) {
            self.drag_frac = ((x - sx) / sw).clamp(0.0, 1.0);
            if id == ID_VOL || id == ID_NPVOL {
                self.volume = self.drag_frac;
                if let Some(p) = &self.player {
                    p.set_volume(self.volume);
                }
            }
        }
    }

    pub fn mouse_down(&mut self) {
        self.hover = self.hit_at(self.mouse);
        self.down = self.hover;
        if let Some(id) = self.hover {
            if matches!(id, ID_SEEK | ID_NPSEEK | ID_VOL | ID_NPVOL | ID_PREAMP | ID_FADE) || (ID_BAND..ID_BAND + BANDS as u32).contains(&id) {
                self.drag = Some(id);
                self.drag_to(id, self.mouse.0, self.mouse.1);
            }
        }
    }

    pub fn mouse_up(&mut self) {
        let down = self.down.take();
        if let Some(id) = self.drag.take() {
            if id == ID_SEEK || id == ID_NPSEEK {
                let d = self.dur();
                self.seek_to(self.drag_frac * d);
            } else {
                self.save_all();
            }
            return;
        }
        self.hover = self.hit_at(self.mouse);
        if down.is_some() && down == self.hover {
            self.click(down.unwrap());
        }
    }

    fn go(&mut self, p: Page) {
        if self.page != p {
            self.page = p;
            self.page_t = 0.0;
            self.page_enter.snap(0.0);
            self.page_enter.set(1.0);
            self.scroll = 0.0;
            self.scroll_t = 0.0;
        }
    }

    fn click(&mut self, id: u32) {
        match id {
            1 => self.go(Page::Home),
            2 => self.go(Page::Search),
            3 => self.go(Page::Library),
            4 => self.go(Page::Stream),
            ID_SETTINGS | ID_GO_SETTINGS => self.go(Page::Settings),
            ID_PLAY => self.toggle(),
            ID_NEXT => self.next(),
            ID_PREV => self.prev(),
            ID_EXPAND => self.np.set(1.0),
            ID_CLOSE => self.np.set(0.0),
            ID_ADD => self.add_folder(),
            ID_SHUF => self.shuffle = !self.shuffle,
            ID_REP => {
                self.repeat = match self.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                }
            }
            ID_EQ_ON => {
                self.set.eq_on = !self.set.eq_on;
                self.setting_changed();
            }
            ID_AUTOMIX => {
                self.set.automix = !self.set.automix;
                self.setting_changed();
            }
            ID_SIMILAR => {
                self.set.autoplay_similar = !self.set.autoplay_similar;
                self.setting_changed();
            }
            ID_LOSSLESS => {
                self.set.lossless = !self.set.lossless;
                self.setting_changed();
            }
            ID_HQ => {
                self.set.hq_resample = !self.set.hq_resample;
                self.setting_changed();
            }
            ID_BADGES => {
                self.set.badges = !self.set.badges;
                self.setting_changed();
            }
            ID_EQ_RESET => {
                self.set.eq = [0.0; BANDS];
                self.set.preamp = 0.0;
                self.setting_changed();
            }
            ID_SIGNIN => self.sign_in(),
            ID_SIGNOUT => self.sign_out(),
            ID_REFRESH_PL => self.fetch_account(),
            i if (ID_PRESET..ID_PRESET + 16).contains(&i) => {
                if let Some((_, g)) = settings::PRESETS.get((i - ID_PRESET) as usize) {
                    self.set.eq = *g;
                    self.set.eq_on = true;
                    self.setting_changed();
                }
            }
            i if (ID_PLAYLIST..ID_PLAYLIST + 200).contains(&i) => self.open_playlist((i - ID_PLAYLIST) as usize),
            i if (ID_RECENT..ID_RECENT + 32).contains(&i) => {
                let l = self.recent.clone();
                self.play_yt(l, (i - ID_RECENT) as usize);
            }
            ID_HELPER => self.install_helper(),
            ID_OPEN_STREAM => self.go(Page::Stream),
            ID_GO_SEARCH => {
                let q = self.yq.clone();
                self.yt_search(q);
            }
            ID_CLEAR => {
                if self.page == Page::Stream {
                    self.yq.clear();
                } else {
                    self.query.clear();
                    self.results_dirty = true;
                }
            }
            ID_HERO_PLAY => {
                if self.has_track() {
                    self.toggle();
                } else if !self.lib.is_empty() {
                    self.play_idx(0);
                }
            }
            i if i >= ID_UPNEXT => {
                let j = (i - ID_UPNEXT) as usize;
                if self.ytrack.is_some() {
                    let l = self.yqueue.clone();
                    self.play_yt(l, j);
                } else {
                    self.play_idx(j);
                }
            }
            i if i >= ID_YROW => {
                let j = (i - ID_YROW) as usize;
                let l = self.yt.clone();
                self.play_yt(l, j);
            }
            i if i >= ID_CARD => self.play_idx((i - ID_CARD) as usize),
            i if i >= ID_ROW => self.play_idx((i - ID_ROW) as usize),
            i if (ID_CHIP..ID_CHIP + 32).contains(&i) => {
                if let Some((label, q)) = CHIPS.get((i - ID_CHIP) as usize) {
                    self.yq = label.to_string();
                    self.yt_search(q.to_string());
                }
            }
            _ => {}
        }
    }

    pub fn wheel(&mut self, dy: f32) {
        if self.np.x > 0.5 {
            return;
        }
        self.scroll_t = (self.scroll_t - dy).clamp(0.0, self.scroll_max.max(0.0));
    }

    fn type_buf(&mut self) -> &mut String {
        if self.page == Page::Stream {
            &mut self.yq
        } else {
            &mut self.query
        }
    }

    pub fn key(&mut self, ev: &KeyEvent) {
        let typing = self.typing();
        match &ev.logical_key {
            Key::Named(NamedKey::Escape) => {
                if self.np.target > 0.5 {
                    self.np.set(0.0);
                } else if typing && !self.type_buf().is_empty() {
                    self.type_buf().clear();
                    self.results_dirty = true;
                }
            }
            Key::Named(NamedKey::Enter) if typing && self.page == Page::Stream => {
                let q = self.yq.clone();
                self.yt_search(q);
            }
            Key::Named(NamedKey::Backspace) if typing => {
                self.type_buf().pop();
                self.results_dirty = true;
            }
            Key::Named(NamedKey::Space) => {
                if typing {
                    self.type_buf().push(' ');
                    self.results_dirty = true;
                } else {
                    self.toggle();
                }
            }
            Key::Named(NamedKey::ArrowRight) if !typing => {
                let t = self.pos() + 5.0;
                self.seek_to(t.min(self.dur()));
            }
            Key::Named(NamedKey::ArrowLeft) if !typing => {
                let t = self.pos() - 5.0;
                self.seek_to(t.max(0.0));
            }
            Key::Named(NamedKey::ArrowUp) | Key::Named(NamedKey::ArrowDown) => {
                let d = if matches!(ev.logical_key, Key::Named(NamedKey::ArrowUp)) { 0.05 } else { -0.05 };
                self.volume = (self.volume + d).clamp(0.0, 1.0);
                if let Some(p) = &self.player {
                    p.set_volume(self.volume);
                }
                self.save_all();
            }
            Key::Named(NamedKey::MediaPlayPause) => self.toggle(),
            Key::Named(NamedKey::MediaTrackNext) => self.next(),
            Key::Named(NamedKey::MediaTrackPrevious) => self.prev(),
            _ => {
                if typing {
                    if let Some(t) = &ev.text {
                        for c in t.chars() {
                            if !c.is_control() {
                                self.type_buf().push(c);
                                self.results_dirty = true;
                            }
                        }
                    }
                }
            }
        }
    }

    // ───────────────────────── small drawing helpers ─────────────────────────

    fn hov(&mut self, id: u32) -> f32 {
        self.hv.entry(id).or_insert_with(|| Spring::tuned(0.0, 300.0, 28.0)).x.clamp(-0.05, 1.05)
    }
    fn prs(&mut self, id: u32) -> f32 {
        self.pr.entry(id).or_insert_with(|| Spring::tuned(0.0, 420.0, 30.0)).x.clamp(-0.05, 1.05)
    }
    fn hit(&mut self, id: u32, x: f32, y: f32, w: f32, h: f32) {
        self.hits.push(Hit { id, x, y, w, h });
    }
    fn txt(&mut self, s: &str, x: f32, y: f32, px: f32, bold: bool, rgb: [f32; 3], a: f32, mw: Option<f32>) -> f32 {
        self.cv.fonts.draw(&mut self.cv.frame, s, x, y, px, bold, rgb, a, mw)
    }
    fn txt_ls(&mut self, s: &str, x: f32, y: f32, px: f32, bold: bool, rgb: [f32; 3], a: f32, mw: Option<f32>, ls: f32) -> f32 {
        self.cv.fonts.draw_ls(&mut self.cv.frame, s, x, y, px, bold, rgb, a, mw, ls)
    }
    fn accent(&self) -> [f32; 3] {
        let c = self.pal[0];
        [lerp(c[0], 1.0, 0.22), lerp(c[1], 1.0, 0.22), lerp(c[2], 1.0, 0.22)]
    }
    fn glass_params(&self, radius: f32) -> Glass {
        let k = self.k;
        let mut g = Glass::new(radius);
        g.bezel = 16.0 * k;
        g.refraction = 8.0 * k;
        g.blur = ((6.0 * k).round() as usize).max(2);
        g
    }
}

// ───────────── demo / screenshot helpers ─────────────
impl App {
    pub fn play_idx_demo(&mut self, i: usize) {
        self.cur = Some(i);
        self.playing = true;
        self.demo_pos = 47.0;
        let (pix, pal) = gen_art(seed_of(&self.lib[i].title), 720);
        self.art_big = Some(pix);
        self.pal_t = pal;
        self.pal = pal;
        self.lyrics = vec![
            (0.0, "Lyrics scroll and glow in time".into()),
            (8.0, "Each line eases into focus".into()),
            (20.0, "While the ones before it fade away".into()),
            (33.0, "Drop a .lrc file next to any song".into()),
            (46.0, "And it plays along with the music".into()),
            (58.0, "Smooth as glass, all the way down".into()),
            (72.0, "Never a hard cut, never a jump".into()),
            (85.0, "Just motion that follows the beat".into()),
        ];
        self.lyric_active = 4.0;
    }

    pub fn set_page_demo(&mut self, p: Page) {
        self.go(p);
    }

    pub fn open_np_demo(&mut self) {
        self.np.set(1.0);
    }

    pub fn set_helper_missing_demo(&mut self) {
        self.helper = Helper::Missing;
    }

    /// Fake signed-in account for screenshots.
    pub fn demo_account(&mut self) {
        self.auth = Some(yt::Auth { cookie_header: String::new(), sapisid: String::new() });
        self.account = Some("Arnav Singh".into());
        for (i, (t, sub)) in [("Liked songs", "Auto playlist"), ("Road trip", "Playlist • 42 songs"), ("Late night focus", "Playlist • 118 songs"), ("Gym 2026", "Playlist • 67 songs"), ("Bollywood classics", "Playlist • 90 songs"), ("Lo-fi study", "Playlist • 31 songs")].iter().enumerate() {
            let id = format!("VLdemo{i}");
            self.playlists.push(yt::Playlist { id: id.clone(), title: t.to_string(), sub: sub.to_string(), art_url: String::new() });
            self.pl_thumbs.insert(id, gen_art(seed_of(t) ^ 0x77, 128).0);
        }
        for (i, (t, ar)) in [("Neon Skyline", "Aurora Vale"), ("Heatwave Letters", "Mira Okafor"), ("Glass Garden", "Lumen Choir"), ("Signal Fire", "Sable Coast")].iter().enumerate() {
            let id = format!("rdemo{i}");
            self.recent.push(YtTrack { id: id.clone(), title: t.to_string(), artist: ar.to_string(), album: String::new(), dur: 200.0, art_url: String::new() });
            self.pl_thumbs.insert(id, gen_art(seed_of(t) ^ 0x51, 128).0);
        }
        self.fmt_info = ("FLAC · 24-bit / 96 kHz".into(), true);
        self.set.eq_on = true;
        self.set.eq = settings::PRESETS[4].1;
        self.set.automix = true;
    }

    /// Fills the YouTube Music page with believable fake results.
    pub fn demo_stream(&mut self, play: Option<usize>) {
        let items = [
            ("Neon Skyline", "Aurora Vale", "Night Drive", 201.0),
            ("Heatwave Letters", "Mira Okafor", "Low Tide Letters", 187.0),
            ("Cold Open", "The Velvet Engines", "Daylight Machines", 233.0),
            ("Paper Planes at Dusk", "Sable Coast", "Night Swim", 176.0),
            ("Glass Garden", "Lumen Choir", "Halo Season", 249.0),
            ("Rewind the Summer", "Kaito Rivera", "Ten Windows", 212.0),
            ("Low Light", "Nova Harbor", "Glass Hours", 194.0),
            ("Echoes in Amber", "Juniper & Moss", "Field Notes", 268.0),
            ("Velvet Hours", "Aurora Vale", "Night Drive", 205.0),
            ("Signal Fire", "Sable Coast", "Night Swim", 181.0),
        ];
        for (i, (t, ar, al, d)) in items.iter().enumerate() {
            let id = format!("demo{i}");
            self.yt.push(YtTrack { id: id.clone(), title: t.to_string(), artist: ar.to_string(), album: al.to_string(), dur: *d, art_url: String::new() });
            let (pix, _) = gen_art(seed_of(t) ^ 0x51, 128);
            self.yt_thumbs.insert(id, pix);
        }
        self.yq = "aurora vale".into();
        self.ylast = self.yq.clone();
        self.go(Page::Stream);
        if let Some(i) = play {
            let t = self.yt[i].clone();
            self.yqueue = self.yt.clone();
            self.yq_idx = i;
            self.ytrack = Some(t.clone());
            self.cur = None;
            self.playing = true;
            self.demo_pos = 71.0;
            let (pix, pal) = gen_art(seed_of(&t.title) ^ 0x51, 720);
            self.art_small = Some(gen_art(seed_of(&t.title) ^ 0x51, 128).0);
            self.art_big = Some(pix);
            self.pal_t = pal;
            self.pal = pal;
            self.lyrics.clear();
        }
    }
}


// ───────────────────────── recently streamed (persisted) ─────────────────────────

fn recent_path() -> Option<PathBuf> {
    Some(settings::config_dir()?.join("recent.tsv"))
}

fn load_recent() -> Vec<YtTrack> {
    let Some(t) = recent_path().and_then(|p| std::fs::read_to_string(p).ok()) else { return Vec::new() };
    t.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 6).then(|| YtTrack { id: f[0].into(), title: f[1].into(), artist: f[2].into(), album: f[3].into(), dur: f[4].parse().unwrap_or(0.0), art_url: f[5].into() })
        })
        .take(12)
        .collect()
}

fn save_recent(v: &[YtTrack]) {
    if let Some(p) = recent_path() {
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let o: String = v
            .iter()
            .map(|t| format!("{}\t{}\t{}\t{}\t{}\t{}\n", t.id, clean(&t.title), clean(&t.artist), clean(&t.album), t.dur, t.art_url))
            .collect();
        let _ = std::fs::write(p, o);
    }
}
