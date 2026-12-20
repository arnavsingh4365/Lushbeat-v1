//! User settings + persistence (config.txt in the Lushbeat config folder).
use std::path::PathBuf;

pub const BANDS: usize = 10;
pub const BAND_HZ: [f32; BANDS] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const BAND_LABEL: [&str; BANDS] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

pub const PRESETS: [(&str, [f32; BANDS]); 7] = [
    ("Flat", [0.0; BANDS]),
    ("Bass boost", [6.0, 5.0, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 5.0, 6.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.5, 2.0, 0.0, -1.0]),
    ("Rock", [4.5, 3.5, 2.0, -1.0, -2.0, 0.0, 2.0, 3.5, 4.5, 5.0]),
    ("Electronic", [5.0, 4.0, 1.0, 0.0, -2.0, 2.0, 1.0, 2.5, 4.0, 4.5]),
    ("Acoustic", [3.0, 3.0, 2.0, 1.0, 1.5, 1.5, 2.5, 3.0, 2.5, 2.0]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub eq_on: bool,
    pub eq: [f32; BANDS],
    pub preamp: f32,
    pub automix: bool,
    pub fade: f32,
    pub autoplay_similar: bool,
    pub lossless: bool,
    pub hq_resample: bool,
    pub badges: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            eq_on: false,
            eq: [0.0; BANDS],
            preamp: 0.0,
            automix: false,
            fade: 6.0,
            autoplay_similar: true,
            lossless: true,
            hq_resample: true,
            badges: true,
        }
    }
}

impl Settings {
    pub fn preset_index(&self) -> Option<usize> {
        PRESETS.iter().position(|(_, g)| g.iter().zip(self.eq.iter()).all(|(a, b)| (a - b).abs() < 0.05))
    }
}

pub struct Config {
    pub folders: Vec<PathBuf>,
    pub volume: f32,
    pub set: Settings,
}

pub fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    let new = base.join("Lushbeat");
    // one-time migration from the app's former name
    let old = base.join("Laya");
    if !new.exists() && old.is_dir() {
        let _ = std::fs::create_dir_all(&new);
        for f in ["config.txt", "yt-dlp.exe", "yt-dlp"] {
            let _ = std::fs::copy(old.join(f), new.join(f));
        }
    }
    Some(new)
}

fn path() -> Option<PathBuf> {
    Some(config_dir()?.join("config.txt"))
}

pub fn parse(text: &str) -> Config {
    let mut c = Config { folders: Vec::new(), volume: 0.8, set: Settings::default() };
    let b = |v: &str| v == "1" || v == "true";
    for l in text.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "folder" => c.folders.push(PathBuf::from(v)),
            "volume" => c.volume = v.parse().unwrap_or(0.8),
            "eq_on" => c.set.eq_on = b(v),
            "eq" => {
                for (i, x) in v.split(',').take(BANDS).enumerate() {
                    c.set.eq[i] = x.trim().parse::<f32>().unwrap_or(0.0).clamp(-12.0, 12.0);
                }
            }
            "preamp" => c.set.preamp = v.parse::<f32>().unwrap_or(0.0).clamp(-12.0, 12.0),
            "automix" => c.set.automix = b(v),
            "fade" => c.set.fade = v.parse::<f32>().unwrap_or(6.0).clamp(1.0, 12.0),
            "autoplay_similar" => c.set.autoplay_similar = b(v),
            "lossless" => c.set.lossless = b(v),
            "hq_resample" => c.set.hq_resample = b(v),
            "badges" => c.set.badges = b(v),
            _ => {}
        }
    }
    c
}

pub fn serialize(folders: &[PathBuf], vol: f32, s: &Settings) -> String {
    let mut o = String::new();
    for f in folders {
        o.push_str(&format!("folder={}\n", f.display()));
    }
    o.push_str(&format!("volume={:.3}\n", vol));
    o.push_str(&format!("eq_on={}\n", s.eq_on as u8));
    let g: Vec<String> = s.eq.iter().map(|x| format!("{x:.1}")).collect();
    o.push_str(&format!("eq={}\n", g.join(",")));
    o.push_str(&format!("preamp={:.1}\n", s.preamp));
    o.push_str(&format!("automix={}\n", s.automix as u8));
    o.push_str(&format!("fade={:.1}\n", s.fade));
    o.push_str(&format!("autoplay_similar={}\n", s.autoplay_similar as u8));
    o.push_str(&format!("lossless={}\n", s.lossless as u8));
    o.push_str(&format!("hq_resample={}\n", s.hq_resample as u8));
    o.push_str(&format!("badges={}\n", s.badges as u8));
    o
}

pub fn load() -> Config {
    let mut c = path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse(&t)).unwrap_or_else(|| parse(""));
    if c.folders.is_empty() {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
        if let Some(m) = home.map(|h| h.join("Music")) {
            if m.is_dir() {
                c.folders.push(m);
            }
        }
    }
    c
}

pub fn save(folders: &[PathBuf], vol: f32, s: &Settings) {
    if let Some(p) = path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, serialize(folders, vol, s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut s = Settings::default();
        s.eq_on = true;
        s.eq[3] = 4.5;
        s.eq[9] = -3.0;
        s.preamp = -2.5;
        s.automix = true;
        s.fade = 8.0;
        s.lossless = false;
        let t = serialize(&[PathBuf::from("/m")], 0.55, &s);
        let c = parse(&t);
        assert_eq!(c.set, s);
        assert_eq!(c.folders, vec![PathBuf::from("/m")]);
        assert!((c.volume - 0.55).abs() < 1e-3);
    }
    #[test]
    fn presets_detected() {
        let mut s = Settings::default();
        assert_eq!(s.preset_index(), Some(0));
        s.eq = PRESETS[3].1;
        assert_eq!(s.preset_index(), Some(3));
        s.eq[0] = 9.0;
        assert_eq!(s.preset_index(), None);
    }
}
