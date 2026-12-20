//! Library scanning, cover-art decoding, LRC lyrics and config persistence.
use crate::audio;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub dur: f32,
}

pub struct Thumb {
    pub idx: usize,
    pub rgba: Vec<u8>,
    pub size: u32,
}

pub type Palette = [[f32; 3]; 3];

/// Addon switch: when off, lossless-only containers are skipped by the scanner.
pub static LOSSLESS_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn is_lossless_ext(e: &str) -> bool {
    matches!(e, "flac" | "wav" | "aif" | "aiff" | "alac" | "caf")
}

pub fn is_audio(p: &Path) -> bool {
    match p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) {
        Some(e) => {
            if is_lossless_ext(&e) && !LOSSLESS_ON.load(std::sync::atomic::Ordering::Relaxed) {
                return false;
            }
            matches!(
                e.as_str(),
                "mp3" | "flac" | "wav" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "aif" | "aiff" | "mp4" | "alac" | "caf" | "mka"
            )
        }
        None => false,
    }
}

pub fn collect(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if depth > 12 {
        return;
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out, depth + 1);
        } else if is_audio(&p) {
            out.push(p);
        }
    }
}

pub fn scan(paths: Vec<PathBuf>, progress: std::sync::Arc<std::sync::atomic::AtomicUsize>) -> Vec<Track> {
    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() {
            collect(&p, &mut files, 0);
        } else if is_audio(&p) {
            files.push(p);
        }
    }
    files.sort();
    files.dedup();
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        if let Some(m) = audio::read_meta(&f, false) {
            out.push(Track { path: f, title: m.title, artist: m.artist, album: m.album, dur: m.duration });
        }
        progress.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    out.sort_by(|a, b| {
        (a.artist.to_lowercase(), a.album.to_lowercase(), a.title.to_lowercase())
            .cmp(&(b.artist.to_lowercase(), b.album.to_lowercase(), b.title.to_lowercase()))
    });
    out
}

fn rgb_to_hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    let d = mx - mn;
    let s = if mx <= 0.0 { 0.0 } else { d / mx };
    (0.0, s, mx)
}

fn palette_of(img: &image::RgbaImage) -> Palette {
    let small = image::imageops::thumbnail(img, 4, 4);
    let mut cells: Vec<[f32; 3]> = small
        .pixels()
        .map(|p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0])
        .collect();
    let mean = {
        let mut m = [0f32; 3];
        for c in &cells {
            for k in 0..3 {
                m[k] += c[k] / cells.len() as f32;
            }
        }
        m
    };
    cells.sort_by(|a, b| {
        let (_, sa, va) = rgb_to_hsv(*a);
        let (_, sb, vb) = rgb_to_hsv(*b);
        (sb * (0.4 + vb)).partial_cmp(&(sa * (0.4 + va))).unwrap_or(std::cmp::Ordering::Equal)
    });
    let dist = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
    let mut pal: Vec<[f32; 3]> = vec![cells[0]];
    for c in &cells {
        if pal.len() >= 3 {
            break;
        }
        if pal.iter().all(|p| dist(*p, *c) > 0.22) {
            pal.push(*c);
        }
    }
    while pal.len() < 3 {
        pal.push(mean);
    }
    for c in pal.iter_mut() {
        let mx = c[0].max(c[1]).max(c[2]).max(0.001);
        let boost = (0.62 / mx).clamp(1.0, 4.0);
        for k in 0..3 {
            c[k] = (c[k] * boost).clamp(0.0, 1.0);
        }
    }
    [pal[0], pal[1], pal[2]]
}

fn premultiply(data: &mut [u8]) {
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            px[0] = (px[0] as u32 * a / 255) as u8;
            px[1] = (px[1] as u32 * a / 255) as u8;
            px[2] = (px[2] as u32 * a / 255) as u8;
        }
    }
}

/// Decodes embedded art to a square RGBA (premultiplied) bitmap + a 3-colour palette.
pub fn decode_art(bytes: &[u8], size: u32) -> Option<(Vec<u8>, Palette)> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = img.resize_to_fill(size, size, image::imageops::FilterType::Triangle).to_rgba8();
    let pal = palette_of(&img);
    let mut data = img.into_raw();
    premultiply(&mut data);
    Some((data, pal))
}

/// Same as `decode_art` but also returns a small copy (crisp at list-row sizes).
/// `trim_bars` crops the black letterbox bars of 4:3 video thumbnails first.
pub fn decode_art_pair(bytes: &[u8], big: u32, small: u32, trim_bars: bool) -> Option<(Vec<u8>, Vec<u8>, Palette)> {
    let mut img = image::load_from_memory(bytes).ok()?;
    if trim_bars {
        let (w, h) = (img.width(), img.height());
        img = img.crop_imm(0, h / 8, w, h - h / 4);
    }
    let b = img.resize_to_fill(big, big, image::imageops::FilterType::Lanczos3).to_rgba8();
    let s = img.resize_to_fill(small, small, image::imageops::FilterType::Lanczos3).to_rgba8();
    let pal = palette_of(&b);
    let (mut bd, mut sd) = (b.into_raw(), s.into_raw());
    premultiply(&mut bd);
    premultiply(&mut sd);
    Some((bd, sd, pal))
}

pub fn load_art(path: &Path, size: u32) -> Option<(Vec<u8>, Palette)> {
    let m = audio::read_meta(path, true)?;
    decode_art(&m.art?, size)
}

pub fn parse_lrc(text: &str) -> Vec<(f32, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while rest.starts_with('[') {
            let end = match rest.find(']') {
                Some(e) => e,
                None => break,
            };
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            if let Some((m, s)) = tag.split_once(':') {
                if let (Ok(m), Ok(s)) = (m.trim().parse::<f32>(), s.trim().parse::<f32>()) {
                    times.push(m * 60.0 + s);
                    continue;
                }
            }
            times.clear();
            break;
        }
        let txt = rest.trim();
        // strip enhanced-LRC word tags like <00:12.30>
        let mut clean = String::new();
        let mut in_tag = false;
        for ch in txt.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => clean.push(ch),
                _ => {}
            }
        }
        for t in times {
            out.push((t, clean.trim().to_string()));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    out
}

pub fn find_lyrics(track: &Path) -> Vec<(f32, String)> {
    let lrc = track.with_extension("lrc");
    match std::fs::read_to_string(lrc) {
        Ok(t) => parse_lrc(&t),
        Err(_) => Vec::new(),
    }
}

pub use crate::settings::config_dir;
