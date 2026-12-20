//! Audio engine: symphonia decoder thread -> shared ring -> cpal output callback.
//! Handles every format symphonia supports (FLAC, ALAC/M4A, MP3, AAC, Vorbis, Opus-in-Ogg, WAV, AIFF...).
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;
use crate::settings::{Settings, BANDS, BAND_HZ};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTagKey};
use symphonia::core::probe::Hint;
use symphonia::core::units::{Time, TimeBase};

// ───────────────────────── metadata ─────────────────────────

pub struct Meta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f32,
    pub art: Option<Vec<u8>>,
}

fn apply(m: &mut Meta, rev: &MetadataRevision, want_art: bool) {
    for tag in rev.tags() {
        let v = tag.value.to_string();
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        match tag.std_key {
            Some(StandardTagKey::TrackTitle) => m.title = v.to_string(),
            Some(StandardTagKey::Artist) => m.artist = v.to_string(),
            Some(StandardTagKey::AlbumArtist) if m.artist.is_empty() => m.artist = v.to_string(),
            Some(StandardTagKey::Album) => m.album = v.to_string(),
            _ => {}
        }
    }
    if want_art && m.art.is_none() {
        if let Some(v) = rev.visuals().first() {
            m.art = Some(v.data.to_vec());
        }
    }
}

fn probe_source(src: Box<dyn MediaSource>, ext: Option<&str>) -> Option<symphonia::core::probe::ProbeResult> {
    let mss = MediaSourceStream::new(src, Default::default());
    let mut hint = Hint::new();
    if let Some(e) = ext {
        hint.with_extension(e);
    }
    symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()
}

fn probe(path: &Path) -> Option<symphonia::core::probe::ProbeResult> {
    let file = File::open(path).ok()?;
    probe_source(Box::new(file), path.extension().and_then(|e| e.to_str()))
}

pub fn read_meta(path: &Path, want_art: bool) -> Option<Meta> {
    let mut probed = probe(path)?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Unknown").to_string();
    let mut m = Meta { title: stem, artist: String::new(), album: String::new(), duration: 0.0, art: None };
    if let Some(md) = probed.metadata.get() {
        if let Some(rev) = md.current() {
            apply(&mut m, rev, want_art);
        }
    }
    {
        let md = probed.format.metadata();
        if let Some(rev) = md.current() {
            apply(&mut m, rev, want_art);
        }
    }
    if let Some(t) = probed.format.default_track() {
        if let (Some(n), Some(sr)) = (t.codec_params.n_frames, t.codec_params.sample_rate) {
            m.duration = n as f32 / sr as f32;
        }
    }
    if m.artist.is_empty() {
        m.artist = "Unknown Artist".into();
    }
    Some(m)
}

// ───────────────────────── decoder ─────────────────────────

pub struct Dec {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    tb: Option<TimeBase>,
    sbuf: Option<SampleBuffer<f32>>,
    pub rate: u32,
    pub ch: usize,
    pub duration: f64,
    pub fmt: String,
    pub lossless: bool,
}

impl Dec {
    pub fn open(path: &Path) -> Option<Dec> {
        Dec::from_probe(probe(path)?)
    }

    /// Opens any seekable byte source (used for network streams, which are AAC in MP4).
    pub fn open_source(src: Box<dyn MediaSource>, ext: &str) -> Option<Dec> {
        Dec::from_probe(probe_source(src, Some(ext))?)
    }

    fn from_probe(probed: symphonia::core::probe::ProbeResult) -> Option<Dec> {
        let format = probed.format;
        let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;
        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .ok()?;
        let rate = track.codec_params.sample_rate.unwrap_or(44100);
        let ch = track.codec_params.channels.map(|c| c.count()).unwrap_or(2);
        let duration = match track.codec_params.n_frames {
            Some(n) => n as f64 / rate as f64,
            None => 0.0,
        };
        let cp = &track.codec_params;
        let short = symphonia::default::get_codecs().get_codec(cp.codec).map(|d| d.short_name).unwrap_or("audio");
        let lossless = short == "flac" || short == "alac" || short.starts_with("pcm");
        let name = match short {
            "flac" => "FLAC".to_string(),
            "alac" => "ALAC".to_string(),
            "aac" => "AAC".to_string(),
            "mp3" => "MP3".to_string(),
            "vorbis" => "Vorbis".to_string(),
            "opus" => "Opus".to_string(),
            s if s.starts_with("pcm") => "PCM".to_string(),
            s => s.to_uppercase(),
        };
        let bits = cp.bits_per_sample.or(cp.bits_per_coded_sample);
        let khz = rate as f32 / 1000.0;
        let fmt = match (lossless, bits) {
            (true, Some(b)) => format!("{name} · {b}-bit / {} kHz", trim_khz(khz)),
            _ => format!("{name} · {} kHz", trim_khz(khz)),
        };
        Some(Dec {
            fmt,
            lossless,
            track_id: track.id,
            tb: track.codec_params.time_base,
            format,
            decoder,
            sbuf: None,
            rate,
            ch,
            duration,
        })
    }

    /// Decodes one packet, appending interleaved f32 to `out`. Returns false at end of stream.
    pub fn next(&mut self, out: &mut Vec<f32>) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(_) => return false,
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(buf) => {
                    let spec = *buf.spec();
                    self.rate = spec.rate;
                    self.ch = spec.channels.count();
                    let need = buf.frames() * self.ch;
                    if self.sbuf.as_ref().map_or(true, |s| s.capacity() < need) {
                        self.sbuf = Some(SampleBuffer::<f32>::new(buf.capacity() as u64, spec));
                    }
                    let sb = self.sbuf.as_mut().unwrap();
                    sb.copy_interleaved_ref(buf);
                    out.extend_from_slice(sb.samples());
                    return true;
                }
                Err(Error::DecodeError(_)) => continue,
                Err(_) => return false,
            }
        }
    }

    pub fn seek(&mut self, secs: f64) -> bool {
        let r = self.format.seek(
            SeekMode::Accurate,
            SeekTo::Time { time: Time::from(secs.max(0.0)), track_id: Some(self.track_id) },
        );
        let _ = self.tb;
        self.decoder.reset();
        r.is_ok()
    }
}

fn trim_khz(k: f32) -> String {
    if (k - k.round()).abs() < 0.01 {
        format!("{}", k.round() as i32)
    } else {
        format!("{k:.1}")
    }
}

// ───────────────────────── effects (EQ, resampler, crossfade settings) ─────────────────────────

/// Settings the audio callback reads lock-free. The UI writes them through `Fx::apply`.
pub struct Fx {
    pub eq_on: AtomicBool,
    pub preamp: AtomicU32,
    pub gains: [AtomicU32; BANDS],
    pub ver: AtomicU32,
    pub hq: AtomicBool,
    pub fade_ms: AtomicU32,
}

impl Fx {
    pub fn new() -> Arc<Fx> {
        Arc::new(Fx {
            eq_on: AtomicBool::new(false),
            preamp: AtomicU32::new(0f32.to_bits()),
            gains: std::array::from_fn(|_| AtomicU32::new(0f32.to_bits())),
            ver: AtomicU32::new(1),
            hq: AtomicBool::new(true),
            fade_ms: AtomicU32::new(6000),
        })
    }
    pub fn apply(&self, s: &Settings) {
        self.eq_on.store(s.eq_on, Ordering::Relaxed);
        self.preamp.store(s.preamp.to_bits(), Ordering::Relaxed);
        for (a, g) in self.gains.iter().zip(s.eq.iter()) {
            a.store(g.to_bits(), Ordering::Relaxed);
        }
        self.hq.store(s.hq_resample, Ordering::Relaxed);
        self.fade_ms.store((s.fade * 1000.0) as u32, Ordering::Relaxed);
        self.ver.fetch_add(1, Ordering::Release);
    }
}

pub const EQ_Q: f32 = 1.05;

/// RBJ peaking filter, normalised: [b0, b1, b2, a1, a2].
pub fn peaking(f: f32, gain_db: f32, q: f32, fs: f32) -> [f32; 5] {
    let a = 10f32.powf(gain_db / 40.0);
    let w = 2.0 * std::f32::consts::PI * f / fs;
    let (sw, cw) = (w.sin(), w.cos());
    let al = sw / (2.0 * q);
    let a0 = 1.0 + al / a;
    [(1.0 + al * a) / a0, (-2.0 * cw) / a0, (1.0 - al * a) / a0, (-2.0 * cw) / a0, (1.0 - al / a) / a0]
}

/// Magnitude (dB) of one biquad at frequency `f`.
fn biquad_db(c: &[f32; 5], f: f32, fs: f32) -> f32 {
    let w = 2.0 * std::f64::consts::PI * f as f64 / fs as f64;
    let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
    let (b0, b1, b2, a1, a2) = (c[0] as f64, c[1] as f64, c[2] as f64, c[3] as f64, c[4] as f64);
    let (nr, ni) = (b0 + b1 * c1 + b2 * c2, -(b1 * s1 + b2 * s2));
    let (dr, di) = (1.0 + a1 * c1 + a2 * c2, -(a1 * s1 + a2 * s2));
    (10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()) as f32
}

/// Total EQ response in dB at `f` (for drawing the curve in Settings).
pub fn eq_curve_db(gains: &[f32; BANDS], preamp: f32, f: f32) -> f32 {
    let fs = 48000.0;
    let mut t = preamp;
    for (b, g) in gains.iter().enumerate() {
        if g.abs() > 0.01 {
            t += biquad_db(&peaking(BAND_HZ[b], *g, EQ_Q, fs), f, fs);
        }
    }
    t
}

struct Eq {
    coef: [[f32; 5]; BANDS],
    on: [bool; BANDS],
    z: [[[f32; 2]; BANDS]; 2],
    pre: f32,
    ver: u32,
    rate: u32,
    any: bool,
}

impl Eq {
    fn new() -> Eq {
        Eq { coef: [[0.0; 5]; BANDS], on: [false; BANDS], z: [[[0.0; 2]; BANDS]; 2], pre: 1.0, ver: 0, rate: 0, any: false }
    }
    fn refresh(&mut self, fx: &Fx, rate: u32) {
        let v = fx.ver.load(Ordering::Acquire);
        if v == self.ver && rate == self.rate {
            return;
        }
        self.ver = v;
        self.rate = rate;
        let enabled = fx.eq_on.load(Ordering::Relaxed);
        let pre_db = f32::from_bits(fx.preamp.load(Ordering::Relaxed));
        let was_any = self.any;
        self.any = false;
        for b in 0..BANDS {
            let g = f32::from_bits(fx.gains[b].load(Ordering::Relaxed));
            self.on[b] = enabled && g.abs() > 0.01 && BAND_HZ[b] < rate as f32 * 0.45;
            if self.on[b] {
                self.coef[b] = peaking(BAND_HZ[b], g, EQ_Q, rate as f32);
                self.any = true;
            }
        }
        self.pre = if enabled { 10f32.powf(pre_db / 20.0) } else { 1.0 };
        if self.any && !was_any {
            self.z = [[[0.0; 2]; BANDS]; 2];
        }
    }
    fn process(&mut self, buf: &mut [f32]) {
        if !self.any && (self.pre - 1.0).abs() < 1e-4 {
            return;
        }
        for fr in buf.chunks_exact_mut(2) {
            for c in 0..2 {
                let mut x = fr[c] * self.pre;
                for b in 0..BANDS {
                    if !self.on[b] {
                        continue;
                    }
                    let k = &self.coef[b];
                    let z = &mut self.z[c][b];
                    let y = k[0] * x + z[0];
                    z[0] = k[1] * x - k[3] * y + z[1];
                    z[1] = k[2] * x - k[4] * y;
                    x = y;
                }
                fr[c] = x;
            }
        }
    }
}

/// Transparent below -1.4 dBFS, then rolls off smoothly instead of hard-clipping.
fn soft(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.85 {
        x
    } else {
        x.signum() * (0.85 + 0.15 * ((a - 0.85) / 0.15).tanh())
    }
}

// ───────────────────────── player ─────────────────────────

pub struct Inner {
    q: VecDeque<f32>,
    rate: u32,
    ch: usize,
    pub pos: f64,
    phase: f64,
    prev: [f32; 2],
    has_prev: bool,
    eof: bool,
    pub loaded: bool,
    finished: bool,
    pub duration: f64,
    err: Option<String>,
    fmt: String,
    lossless: bool,
}

impl Inner {
    fn new() -> Inner {
        Inner {
            q: VecDeque::new(),
            rate: 44100,
            ch: 0,
            pos: 0.0,
            phase: 0.0,
            prev: [0.0; 2],
            has_prev: false,
            eof: false,
            loaded: false,
            finished: false,
            duration: 0.0,
            err: None,
            fmt: String::new(),
            lossless: false,
        }
    }
    /// Drops buffered audio and restarts interpolation state (seek / new track).
    fn clear(&mut self, pos: f64) {
        self.q.clear();
        self.phase = 0.0;
        self.has_prev = false;
        self.pos = pos;
        self.eof = false;
    }
}

pub struct Shared {
    pub inner: Mutex<Inner>,
}

struct Mix {
    paused: AtomicBool,
    volume: AtomicU32,
    /// Fade target per deck (f32 bits): 1.0 = audible, 0.0 = fading out.
    target: [AtomicU32; 2],
}

enum Cmd {
    Load(PathBuf),
    LoadStream(String, Vec<(String, String)>, u64),
    Seek(f64),
}

struct Deck {
    tx: Sender<Cmd>,
    gen: Arc<AtomicU64>,
    sh: Arc<Shared>,
}

impl Deck {
    fn new() -> Deck {
        let sh = Arc::new(Shared { inner: Mutex::new(Inner::new()) });
        let (tx, rx) = mpsc::channel();
        let gen = Arc::new(AtomicU64::new(0));
        {
            let (sh, gen) = (sh.clone(), gen.clone());
            std::thread::spawn(move || decode_loop(rx, sh, gen));
        }
        Deck { tx, gen, sh }
    }
    /// Cancels in-flight work and empties the deck.
    fn reset(&self) -> u64 {
        let g = self.gen.fetch_add(1, Ordering::SeqCst) + 1;
        let mut i = self.sh.inner.lock().unwrap();
        i.clear(0.0);
        i.loaded = false;
        i.finished = false;
        i.duration = 0.0;
        i.err = None;
        i.fmt.clear();
        i.lossless = false;
        g
    }
}

/// Two decks feed one output so the next song can fade in while the current one fades out.
pub struct Player {
    decks: [Deck; 2],
    active: AtomicUsize,
    mix: Arc<Mix>,
    pub fx: Arc<Fx>,
    swapped: Mutex<Option<Instant>>,
    _stream: Option<cpal::Stream>,
    pub has_device: bool,
}

impl Player {
    pub fn new(volume: f32, fx: Arc<Fx>) -> Player {
        let decks = [Deck::new(), Deck::new()];
        let mix = Arc::new(Mix {
            paused: AtomicBool::new(true),
            volume: AtomicU32::new(volume.to_bits()),
            target: [AtomicU32::new(1f32.to_bits()), AtomicU32::new(0f32.to_bits())],
        });
        let stream = open_stream([decks[0].sh.clone(), decks[1].sh.clone()], mix.clone(), fx.clone());
        let has_device = stream.is_some();
        Player { decks, active: AtomicUsize::new(0), mix, fx, swapped: Mutex::new(None), _stream: stream, has_device }
    }

    fn cur(&self) -> &Deck {
        &self.decks[self.active.load(Ordering::SeqCst)]
    }

    /// Starts the next song on the idle deck and fades it in while the current one fades out.
    pub fn crossfade_swap(&self) {
        let a = self.active.load(Ordering::SeqCst);
        let b = 1 - a;
        self.decks[b].reset();
        self.mix.target[b].store(1f32.to_bits(), Ordering::SeqCst);
        self.mix.target[a].store(0f32.to_bits(), Ordering::SeqCst);
        self.active.store(b, Ordering::SeqCst);
        *self.swapped.lock().unwrap() = Some(Instant::now());
        self.mix.paused.store(false, Ordering::Relaxed);
    }

    /// Frees the outgoing deck once its fade has finished. Call once per frame.
    pub fn tick(&self) {
        let mut s = self.swapped.lock().unwrap();
        if let Some(t) = *s {
            let fade = self.fx.fade_ms.load(Ordering::Relaxed) as f32 / 1000.0;
            if t.elapsed().as_secs_f32() > fade + 0.6 {
                let a = self.active.load(Ordering::SeqCst);
                self.decks[1 - a].reset();
                *s = None;
            }
        }
    }

    /// Called when a stream has been requested but its URL is still being resolved.
    pub fn begin_stream(&self) {
        self.cur().reset();
        self.mix.paused.store(false, Ordering::Relaxed);
    }

    pub fn load_stream(&self, url: String, headers: Vec<(String, String)>) {
        let d = self.cur();
        let g = d.gen.load(Ordering::SeqCst);
        let _ = d.tx.send(Cmd::LoadStream(url, headers, g));
    }

    pub fn take_error(&self) -> Option<String> {
        self.cur().sh.inner.lock().unwrap().err.take()
    }

    pub fn load(&self, path: &Path) {
        let d = self.cur();
        d.reset();
        let _ = d.tx.send(Cmd::Load(path.to_path_buf()));
        self.mix.paused.store(false, Ordering::Relaxed);
    }
    pub fn seek(&self, secs: f64) {
        let d = self.cur();
        d.sh.inner.lock().unwrap().clear(secs);
        d.sh.inner.lock().unwrap().finished = false;
        let _ = d.tx.send(Cmd::Seek(secs));
    }
    pub fn set_paused(&self, p: bool) {
        self.mix.paused.store(p, Ordering::Relaxed);
    }
    pub fn paused(&self) -> bool {
        self.mix.paused.load(Ordering::Relaxed)
    }
    pub fn set_volume(&self, v: f32) {
        self.mix.volume.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    pub fn position(&self) -> f64 {
        self.cur().sh.inner.lock().unwrap().pos
    }
    pub fn duration(&self) -> f64 {
        self.cur().sh.inner.lock().unwrap().duration
    }
    pub fn loaded(&self) -> bool {
        self.cur().sh.inner.lock().unwrap().loaded
    }
    pub fn take_finished(&self) -> bool {
        let mut i = self.cur().sh.inner.lock().unwrap();
        std::mem::replace(&mut i.finished, false)
    }
    /// ("FLAC · 24-bit / 96 kHz", is_lossless) of the song that is playing now.
    pub fn format(&self) -> (String, bool) {
        let i = self.cur().sh.inner.lock().unwrap();
        (i.fmt.clone(), i.lossless)
    }
}

fn decode_loop(rx: Receiver<Cmd>, sh: Arc<Shared>, gen: Arc<AtomicU64>) {
    let mut dec: Option<Dec> = None;
    let mut at_eof = false;
    let mut scratch: Vec<f32> = Vec::new();
    loop {
        let backlog = {
            let i = sh.inner.lock().unwrap();
            i.q.len() > i.rate as usize * i.ch.max(1) * 3
        };
        let idle = dec.is_none() || at_eof || backlog;
        let cmd = if idle {
            match rx.recv_timeout(Duration::from_millis(8)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        } else {
            rx.try_recv().ok()
        };
        match cmd {
            Some(Cmd::Load(p)) => {
                dec = Dec::open(&p);
                at_eof = false;
                let mut i = sh.inner.lock().unwrap();
                i.clear(0.0);
                match &dec {
                    Some(d) => {
                        i.rate = d.rate;
                        i.ch = d.ch;
                        i.duration = d.duration;
                        i.fmt = d.fmt.clone();
                        i.lossless = d.lossless;
                        i.finished = false;
                        i.loaded = true;
                    }
                    None => {
                        i.loaded = false;
                        i.eof = true;
                        i.finished = true; // unplayable file: let the UI move on
                    }
                }
                continue;
            }
            Some(Cmd::LoadStream(url, headers, g)) => {
                at_eof = false;
                dec = None;
                if gen.load(Ordering::SeqCst) != g {
                    continue; // superseded while queued
                }
                let opened = crate::stream::HttpSource::open(&url, headers, g, gen.clone())
                    .and_then(|src| Dec::open_source(Box::new(src), "m4a").ok_or_else(|| "unsupported audio format".to_string()));
                if gen.load(Ordering::SeqCst) != g {
                    continue; // user moved on while we were connecting
                }
                let mut i = sh.inner.lock().unwrap();
                i.clear(0.0);
                match opened {
                    Ok(d) => {
                        i.rate = d.rate;
                        i.ch = d.ch;
                        i.duration = d.duration;
                        i.fmt = d.fmt.clone();
                        i.lossless = d.lossless;
                        i.finished = false;
                        i.loaded = true;
                        dec = Some(d);
                    }
                    Err(e) => {
                        i.loaded = false;
                        i.eof = true;
                        i.err = Some(e);
                    }
                }
                continue;
            }
            Some(Cmd::Seek(s)) => {
                if let Some(d) = dec.as_mut() {
                    d.seek(s);
                    at_eof = false;
                    sh.inner.lock().unwrap().clear(s);
                }
                continue;
            }
            None => {}
        }
        if idle {
            continue;
        }
        if let Some(d) = dec.as_mut() {
            scratch.clear();
            let more = d.next(&mut scratch);
            let mut i = sh.inner.lock().unwrap();
            if !scratch.is_empty() {
                i.rate = d.rate;
                i.ch = d.ch;
                i.q.extend(scratch.drain(..));
            }
            if !more {
                i.eof = true;
                at_eof = true;
            }
        }
    }
}

// ───────────────────────── output ─────────────────────────

struct Cb {
    gain: f32,
    xf: [f32; 2],
    mixbuf: Vec<f32>,
    eq: Eq,
}

impl Cb {
    fn new() -> Cb {
        Cb { gain: 0.0, xf: [1.0, 0.0], mixbuf: Vec::new(), eq: Eq::new() }
    }
}

fn open_stream(decks: [Arc<Shared>; 2], mix: Arc<Mix>, fx: Arc<Fx>) -> Option<cpal::Stream> {
    let host = cpal::default_host();
    let dev = host.default_output_device()?;
    let cfg = dev.default_output_config().ok()?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let stream = match fmt {
        cpal::SampleFormat::F32 => build::<f32>(&dev, &config, decks, mix, fx),
        cpal::SampleFormat::I16 => build::<i16>(&dev, &config, decks, mix, fx),
        cpal::SampleFormat::U16 => build::<u16>(&dev, &config, decks, mix, fx),
        cpal::SampleFormat::I32 => build::<i32>(&dev, &config, decks, mix, fx),
        _ => None,
    }?;
    stream.play().ok()?;
    Some(stream)
}

fn build<T>(dev: &cpal::Device, config: &cpal::StreamConfig, decks: [Arc<Shared>; 2], mix: Arc<Mix>, fx: Arc<Fx>) -> Option<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let out_ch = config.channels as usize;
    let out_rate = config.sample_rate.0;
    let mut tmp: Vec<f32> = Vec::new();
    let mut cb = Cb::new();
    dev.build_output_stream(
        config,
        move |data: &mut [T], _| {
            tmp.resize(data.len(), 0.0);
            fill(&decks, &mix, &fx, &mut cb, &mut tmp, out_ch, out_rate);
            for (d, s) in data.iter_mut().zip(tmp.iter()) {
                *d = T::from_sample(*s);
            }
        },
        |e| eprintln!("audio error: {e}"),
        None,
    )
    .ok()
}

fn fill(decks: &[Arc<Shared>; 2], mix: &Mix, fx: &Fx, cb: &mut Cb, out: &mut [f32], out_ch: usize, out_rate: u32) {
    let vol = f32::from_bits(mix.volume.load(Ordering::Relaxed));
    let target = if mix.paused.load(Ordering::Relaxed) { 0.0 } else { 1.0 };
    if target == 0.0 && cb.gain <= 0.0001 {
        cb.gain = 0.0;
        out.fill(0.0);
        return;
    }
    let frames = out.len() / out_ch.max(1);
    cb.mixbuf.clear();
    cb.mixbuf.resize(frames * 2, 0.0);
    let fade = (fx.fade_ms.load(Ordering::Relaxed) as f32 / 1000.0).max(0.05);
    let inc = 1.0 / (fade * out_rate as f32);
    let hq = fx.hq.load(Ordering::Relaxed);
    for d in 0..2 {
        let tgt = f32::from_bits(mix.target[d].load(Ordering::Relaxed));
        mix_deck(&decks[d], &mut cb.mixbuf, out_rate, &mut cb.xf[d], tgt, inc, hq);
    }
    cb.eq.refresh(fx, out_rate);
    cb.eq.process(&mut cb.mixbuf);
    let ginc = 1.0 / (0.06 * out_rate as f32);
    for (f, frame) in out.chunks_mut(out_ch).enumerate() {
        cb.gain += (target - cb.gain).clamp(-ginc, ginc);
        let g = vol * cb.gain;
        let (l, r) = (soft(cb.mixbuf[f * 2] * g), soft(cb.mixbuf[f * 2 + 1] * g));
        if out_ch == 1 {
            frame[0] = (l + r) * 0.5;
        } else {
            frame[0] = l;
            frame[1] = r;
            for s in frame.iter_mut().skip(2) {
                *s = 0.0;
            }
        }
    }
}

/// Catmull-Rom interpolation between p1 and p2 (t in 0..1).
#[inline]
fn cubic(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
}

/// Pulls one deck, resamples to the device rate and adds it to the stereo mix buffer with an equal-power fade.
fn mix_deck(sh: &Shared, buf: &mut [f32], out_rate: u32, xf: &mut f32, tgt: f32, inc: f32, hq: bool) {
    let frames = buf.len() / 2;
    if *xf <= 0.0 && tgt <= 0.0 {
        return;
    }
    let mut i = sh.inner.lock().unwrap();
    let ch = i.ch;
    if ch == 0 || !i.loaded {
        *xf = (*xf + (tgt - *xf).clamp(-inc * frames as f32, inc * frames as f32)).clamp(0.0, 1.0);
        return;
    }
    let step = i.rate as f64 / out_rate as f64;
    for f in 0..frames {
        *xf += (tgt - *xf).clamp(-inc, inc);
        let g = if *xf >= 1.0 { 1.0 } else { (*xf * std::f32::consts::FRAC_PI_2).sin() };
        let have = i.q.len();
        if have < ch {
            if i.eof {
                i.finished = true;
                i.loaded = false;
            }
            continue;
        }
        if have < 2 * ch && !i.eof {
            continue; // underrun, wait for the decoder
        }
        let t = i.phase as f32;
        let nk = if have >= 2 * ch { 1 } else { 0 };
        let chn = |c: usize| if ch == 1 { 0 } else { c.min(ch - 1) };
        let (l, r);
        if hq && have >= 3 * ch && step != 1.0 {
            let prev = if i.has_prev { i.prev } else { [i.q[chn(0)], i.q[chn(1)]] };
            l = cubic(prev[0], i.q[chn(0)], i.q[ch + chn(0)], i.q[2 * ch + chn(0)], t);
            r = cubic(prev[1], i.q[chn(1)], i.q[ch + chn(1)], i.q[2 * ch + chn(1)], t);
        } else {
            let (l0, r0, l1, r1) = (i.q[chn(0)], i.q[chn(1)], i.q[nk * ch + chn(0)], i.q[nk * ch + chn(1)]);
            l = l0 + (l1 - l0) * t;
            r = r0 + (r1 - r0) * t;
        }
        buf[f * 2] += l * g;
        buf[f * 2 + 1] += r * g;
        i.phase += step;
        while i.phase >= 1.0 {
            if i.q.len() >= ch {
                let (a, b) = (i.q[chn(0)], i.q[chn(1)]);
                i.prev = [a, b];
                i.has_prev = true;
                for _ in 0..ch {
                    i.q.pop_front();
                }
            }
            i.phase -= 1.0;
            i.pos += 1.0 / i.rate as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_gain_db(f: f32, gains: [f32; BANDS], pre: f32) -> f32 {
        let fx = Fx::new();
        let mut s = Settings::default();
        s.eq_on = true;
        s.eq = gains;
        s.preamp = pre;
        fx.apply(&s);
        let fs = 48000u32;
        let mut eq = Eq::new();
        eq.refresh(&fx, fs);
        let n = 48000;
        let mut buf: Vec<f32> = (0..n).flat_map(|k| {
            let v = 0.1 * (2.0 * std::f32::consts::PI * f * k as f32 / fs as f32).sin();
            [v, v]
        }).collect();
        eq.process(&mut buf);
        let rms = |x: &[f32]| (x.iter().step_by(2).map(|v| v * v).sum::<f32>() / (x.len() / 2) as f32).sqrt();
        20.0 * (rms(&buf[n..]) / (0.1 / 2f32.sqrt())).log10()
    }

    #[test]
    fn eq_boosts_the_right_band() {
        let mut g = [0.0; BANDS];
        g[5] = 6.0; // 1 kHz
        assert!((sine_gain_db(1000.0, g, 0.0) - 6.0).abs() < 0.3);
        assert!(sine_gain_db(100.0, g, 0.0).abs() < 0.8);
        assert!(sine_gain_db(10000.0, g, 0.0).abs() < 0.8);
        assert!((eq_curve_db(&g, 0.0, 1000.0) - 6.0).abs() < 0.2);
    }

    #[test]
    fn flat_eq_is_transparent_and_preamp_works() {
        assert!(sine_gain_db(440.0, [0.0; BANDS], 0.0).abs() < 0.01);
        assert!((sine_gain_db(440.0, [0.0; BANDS], -6.0) + 6.0).abs() < 0.1);
    }

    #[test]
    fn cubic_follows_a_ramp_exactly() {
        // a straight line must be reproduced by the interpolator
        for t in [0.0, 0.25, 0.5, 0.9] {
            let v = cubic(0.0, 1.0, 2.0, 3.0, t);
            assert!((v - (1.0 + t)).abs() < 1e-5);
        }
    }

    fn deck_with(frames: usize, val: f32) -> Arc<Shared> {
        let sh = Arc::new(Shared { inner: Mutex::new(Inner::new()) });
        {
            let mut i = sh.inner.lock().unwrap();
            i.ch = 1;
            i.rate = 48000;
            i.loaded = true;
            i.eof = true;
            i.q.extend(std::iter::repeat(val).take(frames));
        }
        sh
    }

    #[test]
    fn crossfade_is_equal_power() {
        // two constant decks crossfading: summed power stays flat
        let a = deck_with(48000, 1.0);
        let b = deck_with(48000, 1.0);
        let n = 4800;
        let (mut ba, mut bb) = (vec![0.0f32; n * 2], vec![0.0f32; n * 2]);
        let inc = 1.0 / (0.1 * 48000.0);
        let (mut xa, mut xb) = (1.0f32, 0.0f32);
        mix_deck(&a, &mut ba, 48000, &mut xa, 0.0, inc, true);
        mix_deck(&b, &mut bb, 48000, &mut xb, 1.0, inc, true);
        assert!(xa <= 0.0 + 1e-3 && xb >= 1.0 - 1e-3);
        for k in (200..n - 200).step_by(97) {
            let p = ba[k * 2].powi(2) + bb[k * 2].powi(2);
            assert!((p - 1.0).abs() < 0.02, "power {p} at {k}");
        }
    }

    #[test]
    fn resampling_changes_length_by_rate_ratio() {
        let sh = deck_with(44100, 0.5);
        sh.inner.lock().unwrap().rate = 44100;
        let mut buf = vec![0.0f32; 96000 * 2];
        let mut xf = 1.0;
        mix_deck(&sh, &mut buf, 48000, &mut xf, 1.0, 0.001, true);
        let nz = buf.chunks(2).filter(|f| f[0].abs() > 0.4).count();
        assert!((nz as i64 - 48000).abs() < 8, "got {nz}");
    }
}
