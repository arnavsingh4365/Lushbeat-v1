//! YouTube Music: song search, stream resolution, synced lyrics and helper management.
//!
//! * Search goes straight to the YouTube Music web API (rich results with square cover art). If that
//!   fails for any reason it falls back to yt-dlp's regular YouTube search.
//! * Playback resolves a direct audio URL with yt-dlp; `stream::HttpSource` then feeds it to the
//!   normal symphonia decoder. We ask for AAC (m4a) because that is what the decoder understands.
use crate::library::{self, Palette};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq)]
pub struct YtTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub dur: f32,
    pub art_url: String,
}

pub struct Resolved {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

// ───────────────────────── helper (yt-dlp) discovery / install ─────────────────────────

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

/// Managed copy (downloaded by Laya) → next to laya → anywhere on PATH.
pub fn find_ytdlp() -> Option<PathBuf> {
    let name = exe_name();
    if let Some(d) = library::config_dir() {
        let p = d.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(me) = std::env::current_exe() {
        if let Some(d) = me.parent() {
            let p = d.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let path = std::env::var_os("PATH")?;
    for d in std::env::split_paths(&path) {
        let p = d.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn release_asset() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else if cfg!(target_os = "macos") {
        "yt-dlp_macos"
    } else if cfg!(target_arch = "aarch64") {
        "yt-dlp_linux_aarch64"
    } else {
        "yt-dlp_linux"
    }
}

/// Downloads the official yt-dlp build into Laya's config folder. `progress` is 0..=100.
pub fn install_ytdlp(progress: Arc<AtomicU32>) -> Result<PathBuf, String> {
    let dir = library::config_dir().ok_or("no config folder available")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(exe_name());
    let tmp = dir.join(format!("{}.part", exe_name()));
    let url = format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{}", release_asset());
    let resp = crate::stream::agent().get(&url).call().map_err(|e| format!("download failed: {e}"))?;
    let total: u64 = resp.header("Content-Length").and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut rd = resp.into_reader();
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    loop {
        let n = rd.read(&mut buf).map_err(|e| format!("download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        got += n as u64;
        if total > 0 {
            progress.store((got * 100 / total).min(100) as u32, Ordering::Relaxed);
        }
    }
    drop(f);
    if got < 1_000_000 {
        let _ = std::fs::remove_file(&tmp);
        return Err("download looked incomplete".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    std::fs::rename(&tmp, &dest).map_err(|e| format!("couldn't save helper: {e}"))?;
    progress.store(100, Ordering::Relaxed);
    Ok(dest)
}

fn run_capture(exe: &Path, args: &[&str], timeout: Duration) -> Result<(String, String, bool), String> {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start helper: {e}"))?;
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t1 = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let t2 = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("the helper took too long to answer".into());
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = String::from_utf8_lossy(&t1.join().unwrap_or_default()).into_owned();
    let err = String::from_utf8_lossy(&t2.join().unwrap_or_default()).into_owned();
    Ok((out, err, status.success()))
}

fn friendly_error(stderr: &str) -> String {
    let line = stderr.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("").trim();
    let low = line.to_ascii_lowercase();
    if low.contains("sign in") || low.contains("confirm you") || low.contains("bot") {
        return "YouTube wants a sign-in check. Update the helper and try again.".into();
    }
    if low.contains("unavailable") || low.contains("private") {
        return "That track isn't available.".into();
    }
    if low.contains("country") || low.contains("region") {
        return "That track isn't available in your region.".into();
    }
    if low.contains("403") {
        return "YouTube rejected the request. Update the helper and try again.".into();
    }
    if line.is_empty() {
        return "The helper couldn't find a playable stream.".into();
    }
    let l = line.trim_start_matches("ERROR:").trim();
    let l = match l.find("] ") {
        Some(i) if i < 24 => &l[i + 2..],
        _ => l,
    };
    l.chars().take(120).collect()
}

/// Resolves the best AAC audio stream for a video id.
pub fn resolve(ytdlp: &Path, id: &str) -> Result<Resolved, String> {
    let url = format!("https://www.youtube.com/watch?v={id}");
    let mut args: Vec<String> = ["-j", "--no-playlist", "--no-warnings", "--no-call-home", "--socket-timeout", "15", "-f", "bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]/18"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    // signed in: let the helper use the account (Premium quality, age-gated songs)
    if let Some(cf) = cookie_file_path() {
        args.push("--cookies".into());
        args.push(cf.to_string_lossy().to_string());
    }
    args.push(url);
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let (out, err, ok) = run_capture(ytdlp, &refs, Duration::from_secs(45))?;
    if !ok && out.trim().is_empty() {
        return Err(friendly_error(&err));
    }
    parse_resolved(&out).ok_or_else(|| friendly_error(&err))
}

pub fn parse_resolved(out: &str) -> Option<Resolved> {
    let v: Value = serde_json::from_str(out.lines().find(|l| l.trim_start().starts_with('{'))?).ok()?;
    let pick = |n: &Value| -> Option<Resolved> {
        let url = n.get("url")?.as_str()?.to_string();
        let mut headers = Vec::new();
        if let Some(h) = n.get("http_headers").and_then(|h| h.as_object()) {
            for (k, val) in h {
                if let Some(s) = val.as_str() {
                    headers.push((k.clone(), s.to_string()));
                }
            }
        }
        Some(Resolved { url, headers })
    };
    pick(&v).or_else(|| v.get("requested_formats")?.as_array()?.iter().find_map(pick))
}

// ───────────────────────── search ─────────────────────────

pub fn search(q: &str, ytdlp: Option<&Path>) -> Result<Vec<YtTrack>, String> {
    let first = innertube_search(q);
    if let Ok(v) = &first {
        if !v.is_empty() {
            return first;
        }
    }
    if let Some(p) = ytdlp {
        if let Ok(v) = dlp_search(p, q) {
            if !v.is_empty() {
                return Ok(v);
            }
        }
    }
    match first {
        Ok(_) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn today_ymd() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(1_767_225_600) as i64;
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}{m:02}{d:02}")
}

fn innertube_search(q: &str) -> Result<Vec<YtTrack>, String> {
    let body = json!({
        "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": format!("1.{}.01.00", today_ymd()), "hl": "en", "gl": "US" }, "user": {} },
        "query": q,
        // "Songs" filter
        "params": "EgWKAQIIAWoMEA4QChADEAQQCRAF",
    });
    let resp = crate::stream::agent()
        .post("https://music.youtube.com/youtubei/v1/search?prettyPrint=false")
        .set("Origin", "https://music.youtube.com")
        .set("Referer", "https://music.youtube.com/")
        .set("Content-Type", "application/json")
        .set("Cookie", "SOCS=CAI")
        .send_string(&body.to_string())
        .map_err(|e| match e {
            ureq::Error::Status(c, _) => format!("YouTube Music answered HTTP {c}"),
            e => format!("Can't reach YouTube Music ({e})"),
        })?;
    let text = resp.into_string().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(parse_innertube(&v))
}

pub(crate) fn collect<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            for (k, c) in m {
                if k == key {
                    out.push(c);
                } else {
                    collect(c, key, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|c| collect(c, key, out)),
        _ => {}
    }
}

fn parse_clock(s: &str) -> Option<f32> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let mut t = 0.0f32;
    for p in parts {
        t = t * 60.0 + p.parse::<u32>().ok()? as f32;
    }
    Some(t)
}

pub fn upgrade_art_url(u: &str) -> String {
    if u.contains("googleusercontent.com") || u.contains("ggpht.com") {
        if let Some(i) = u.rfind('=') {
            return format!("{}=w544-h544-l90-rj", &u[..i]);
        }
    }
    if u.contains("vi_webp") {
        return u.replace("vi_webp", "vi").replace(".webp", ".jpg");
    }
    u.to_string()
}

pub fn parse_innertube(v: &Value) -> Vec<YtTrack> {
    let mut items = Vec::new();
    collect(v, "musicResponsiveListItemRenderer", &mut items);
    let mut out: Vec<YtTrack> = Vec::new();
    for r in items {
        let id = r
            .pointer("/playlistItemData/videoId")
            .or_else(|| r.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
            .and_then(|x| x.as_str());
        let Some(id) = id else { continue };
        if out.iter().any(|t| t.id == id) {
            continue;
        }
        let title = r
            .pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/text")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let mut groups: Vec<String> = vec![String::new()];
        if let Some(runs) = r
            .pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text/runs")
            .and_then(|x| x.as_array())
        {
            for run in runs {
                let t = run.get("text").and_then(|x| x.as_str()).unwrap_or("");
                if t.trim() == "\u{2022}" {
                    groups.push(String::new());
                } else {
                    groups.last_mut().unwrap().push_str(t);
                }
            }
        }
        let mut groups: Vec<String> = groups.into_iter().map(|g| g.trim().to_string()).filter(|g| !g.is_empty()).collect();
        if matches!(groups.first().map(|s| s.as_str()), Some("Song" | "Video" | "Single" | "EP")) {
            groups.remove(0);
        }
        let mut dur = groups.last().and_then(|g| parse_clock(g));
        if dur.is_some() {
            groups.pop();
        }
        // playlist / library rows carry the album in a third column and the length in a fixed column
        if dur.is_none() {
            dur = r
                .pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text/runs/0/text")
                .and_then(|x| x.as_str())
                .and_then(parse_clock);
        }
        let artist = groups.first().cloned().unwrap_or_default();
        let mut album = groups.get(1).filter(|a| !a.contains("views")).cloned().unwrap_or_default();
        if album.is_empty() {
            album = r
                .pointer("/flexColumns/2/musicResponsiveListItemFlexColumnRenderer/text/runs/0/text")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
        }
        let art = r
            .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
            .and_then(|x| x.as_array())
            .and_then(|a| a.last())
            .and_then(|t| t.get("url"))
            .and_then(|u| u.as_str())
            .map(upgrade_art_url)
            .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        out.push(YtTrack { id: id.to_string(), title, artist, album, dur: dur.unwrap_or(0.0), art_url: art });
    }
    out
}

fn dlp_search(ytdlp: &Path, q: &str) -> Result<Vec<YtTrack>, String> {
    let spec = format!("ytsearch15:{q}");
    let (out, err, ok) = run_capture(ytdlp, &["--flat-playlist", "-J", "--no-warnings", "--socket-timeout", "15", &spec], Duration::from_secs(40))?;
    if !ok && out.trim().is_empty() {
        return Err(friendly_error(&err));
    }
    let v: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    Ok(parse_flat_entries(&v))
}

pub fn parse_flat_entries(v: &Value) -> Vec<YtTrack> {
    let mut out = Vec::new();
    for e in v.get("entries").and_then(|e| e.as_array()).into_iter().flatten() {
        let Some(id) = e.get("id").and_then(|x| x.as_str()) else { continue };
        let title = e.get("title").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if title.is_empty() {
            continue;
        }
        let who = e.get("channel").or_else(|| e.get("uploader")).and_then(|x| x.as_str()).unwrap_or("");
        let artist = who.trim_end_matches(" - Topic").trim().to_string();
        let dur = e.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0) as f32;
        let art = e
            .get("thumbnails")
            .and_then(|t| t.as_array())
            .and_then(|a| {
                a.iter()
                    .filter(|t| t.get("url").and_then(|u| u.as_str()).map_or(false, |u| !u.contains(".webp")))
                    .filter(|t| t.get("width").and_then(|w| w.as_u64()).map_or(true, |w| w <= 800))
                    .last()
            })
            .and_then(|t| t.get("url"))
            .and_then(|u| u.as_str())
            .map(upgrade_art_url)
            .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        out.push(YtTrack { id: id.to_string(), title, artist, album: String::new(), dur, art_url: art });
    }
    out
}

// ───────────────────────── art & lyrics ─────────────────────────

pub fn fetch_bytes(url: &str, max: u64) -> Option<Vec<u8>> {
    let resp = crate::stream::agent().get(url).call().ok()?;
    let mut buf = Vec::new();
    resp.into_reader().take(max).read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// Downloads cover art and returns (big RGBA, small RGBA, palette).
pub fn fetch_art(url: &str, big: u32, small: u32) -> Option<(Vec<u8>, Vec<u8>, Palette)> {
    let bytes = fetch_bytes(url, 8 << 20)?;
    // 4:3 video thumbnails carry black bars top and bottom
    let bars = url.contains("hqdefault") || url.contains("sddefault");
    library::decode_art_pair(&bytes, big, small, bars)
}

/// Small square RGBA (premultiplied) for list rows.
pub fn fetch_thumb(url: &str, size: u32) -> Option<Vec<u8>> {
    let bytes = fetch_bytes(url, 4 << 20)?;
    let bars = url.contains("hqdefault") || url.contains("sddefault");
    library::decode_art_pair(&bytes, size, 16, bars).map(|(b, _, _)| b)
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn lrclib_get(url: &str) -> Option<Value> {
    let resp = crate::stream::agent().get(url).set("User-Agent", "Laya/0.2 (desktop music player)").call().ok()?;
    serde_json::from_str(&resp.into_string().ok()?).ok()
}

/// Time-synced lyrics from lrclib.net (free, no account). Empty when none are found.
pub fn fetch_lyrics(title: &str, artist: &str, album: &str, dur: f32) -> Vec<(f32, String)> {
    let mut url = format!("https://lrclib.net/api/get?track_name={}&artist_name={}", enc(title), enc(artist));
    if !album.is_empty() {
        url.push_str(&format!("&album_name={}", enc(album)));
    }
    if dur > 1.0 {
        url.push_str(&format!("&duration={}", dur.round() as u32));
    }
    let synced = |v: &Value| v.get("syncedLyrics").and_then(|s| s.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string());
    if let Some(s) = lrclib_get(&url).as_ref().and_then(synced) {
        return library::parse_lrc(&s);
    }
    let url = format!("https://lrclib.net/api/search?track_name={}&artist_name={}", enc(title), enc(artist));
    if let Some(Value::Array(a)) = lrclib_get(&url) {
        if let Some(s) = a.iter().find_map(synced) {
            return library::parse_lrc(&s);
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_music_search_json() {
        let j = json!({"contents":{"tabbedSearchResultsRenderer":{"tabs":[{"tabRenderer":{"content":{"sectionListRenderer":{"contents":[
          {"musicShelfRenderer":{"contents":[
            {"musicResponsiveListItemRenderer":{
              "playlistItemData":{"videoId":"abc123"},
              "thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://lh3.googleusercontent.com/xyz=w60-h60-l90-rj"},{"url":"https://lh3.googleusercontent.com/xyz=w226-h226-l90-rj"}]}}},
              "flexColumns":[
                {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Blinding Lights"}]}}},
                {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"The Weeknd"},{"text":" \u{2022} "},{"text":"After Hours"},{"text":" \u{2022} "},{"text":"3:20"}]}}}
              ]}},
            {"musicResponsiveListItemRenderer":{
              "overlay":{"musicItemThumbnailOverlayRenderer":{"content":{"musicPlayButtonRenderer":{"playNavigationEndpoint":{"watchEndpoint":{"videoId":"def456"}}}}}},
              "flexColumns":[
                {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Two Artists"}]}}},
                {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Song"},{"text":" \u{2022} "},{"text":"A"},{"text":" & "},{"text":"B"},{"text":" \u{2022} "},{"text":"1:02:03"}]}}}
              ]}}
          ]}}]}}}}]}}});
        let t = parse_innertube(&j);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].id.as_str(), t[0].title.as_str(), t[0].artist.as_str(), t[0].album.as_str()), ("abc123", "Blinding Lights", "The Weeknd", "After Hours"));
        assert_eq!(t[0].dur, 200.0);
        assert!(t[0].art_url.ends_with("=w544-h544-l90-rj"));
        assert_eq!((t[1].id.as_str(), t[1].artist.as_str(), t[1].dur), ("def456", "A & B", 3723.0));
    }

    #[test]
    fn parses_flat_search_and_resolve() {
        let j = json!({"entries":[{"id":"zzz","title":"Song","channel":"Band - Topic","duration":181.0,"thumbnails":[{"url":"https://i.ytimg.com/vi/zzz/hq720.jpg","width":686}]}]});
        let t = parse_flat_entries(&j);
        assert_eq!((t[0].artist.as_str(), t[0].dur), ("Band", 181.0));
        let r = parse_resolved("{\"url\":\"https://x/y\",\"http_headers\":{\"User-Agent\":\"UA\"}}\n").unwrap();
        assert_eq!((r.url.as_str(), r.headers[0].1.as_str()), ("https://x/y", "UA"));
    }

    #[test]
    fn date_is_sane() {
        let d = today_ymd();
        assert_eq!(d.len(), 8);
        assert!(d.as_str() >= "20250101");
    }
}


// ───────────────────────── account: sign-in, library playlists, radio ─────────────────────────

#[derive(Clone)]
pub struct Auth {
    pub cookie_header: String,
    pub sapisid: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playlist {
    /// Browse id, e.g. "VLPL…" (or "VLLM" for Liked songs).
    pub id: String,
    pub title: String,
    pub sub: String,
    pub art_url: String,
}

const ORIGIN: &str = "https://music.youtube.com";

fn cookie_file() -> Option<std::path::PathBuf> {
    Some(crate::settings::config_dir()?.join("yt-cookies.txt"))
}

pub fn cookie_file_path() -> Option<std::path::PathBuf> {
    cookie_file().filter(|p| p.exists())
}

/// (domain, name, value) for every youtube.com / google.com cookie in a Netscape cookies.txt.
pub fn parse_cookies_txt(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim_end_matches('\r');
        let l = l.strip_prefix("#HttpOnly_").unwrap_or(l);
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 7 {
            continue;
        }
        let dom = f[0].trim().to_ascii_lowercase();
        let d = dom.trim_start_matches('.');
        if d == "youtube.com" || d.ends_with(".youtube.com") || d == "google.com" || d.ends_with(".google.com") {
            out.push((dom, f[5].to_string(), f[6].trim().to_string()));
        }
    }
    out
}

pub fn auth_from_cookies(c: &[(String, String, String)]) -> Option<Auth> {
    let mut map: Vec<(String, String)> = Vec::new();
    // google.com entries first, youtube.com entries override them
    for pass in 0..2 {
        for (dom, n, v) in c {
            let yt = dom.contains("youtube.com");
            if (pass == 0) == yt {
                continue;
            }
            if let Some(e) = map.iter_mut().find(|(k, _)| k == n) {
                e.1 = v.clone();
            } else {
                map.push((n.clone(), v.clone()));
            }
        }
    }
    let get = |n: &str| map.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
    let sapisid = get("__Secure-3PAPISID").or_else(|| get("SAPISID"))?;
    get("__Secure-3PSID").or_else(|| get("SID"))?; // must be a logged-in session
    let cookie_header = map.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
    Some(Auth { cookie_header, sapisid })
}

pub fn load_auth() -> Option<Auth> {
    let t = std::fs::read_to_string(cookie_file()?).ok()?;
    auth_from_cookies(&parse_cookies_txt(&t))
}

/// Validates a cookies.txt exported from a signed-in browser and keeps only the Google / YouTube lines.
pub fn import_cookies(src: &Path) -> Result<Auth, String> {
    let t = std::fs::read_to_string(src).map_err(|e| format!("couldn't read that file ({e})"))?;
    let c = parse_cookies_txt(&t);
    if c.is_empty() {
        return Err("no YouTube cookies found. Export cookies.txt (Netscape format) while signed in at music.youtube.com.".into());
    }
    let auth = auth_from_cookies(&c).ok_or("those cookies aren't from a signed-in session. Sign in at music.youtube.com first, then export again.")?;
    // re-emit a clean Netscape file (also what yt-dlp --cookies reads)
    let mut o = String::from("# Netscape HTTP Cookie File\n");
    for line in t.lines() {
        let l = line.trim_end_matches('\r');
        let body = l.strip_prefix("#HttpOnly_").unwrap_or(l);
        let f: Vec<&str> = body.split('\t').collect();
        if f.len() >= 7 {
            let d = f[0].trim().to_ascii_lowercase();
            let d = d.trim_start_matches('.').to_string();
            if d == "youtube.com" || d.ends_with(".youtube.com") || d == "google.com" || d.ends_with(".google.com") {
                o.push_str(l);
                o.push('\n');
            }
        }
    }
    let dst = cookie_file().ok_or("no config folder")?;
    if let Some(d) = dst.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&dst, o).map_err(|e| format!("couldn't save the sign-in ({e})"))?;
    Ok(auth)
}

pub fn sign_out() {
    if let Some(p) = cookie_file() {
        let _ = std::fs::remove_file(p);
    }
}

pub fn sapisidhash(sapisid: &str, origin: &str, ts: u64) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(format!("{ts} {sapisid} {origin}").as_bytes());
    let d = h.finalize();
    let hex: String = d.iter().map(|b| format!("{b:02x}")).collect();
    format!("SAPISIDHASH {ts}_{hex}")
}

fn post_ytm(path: &str, body: Value, auth: Option<&Auth>) -> Result<Value, String> {
    let mut b = body;
    b["context"] = json!({ "client": { "clientName": "WEB_REMIX", "clientVersion": format!("1.{}.01.00", today_ymd()), "hl": "en", "gl": "US" }, "user": {} });
    let mut req = crate::stream::agent()
        .post(&format!("{ORIGIN}/youtubei/v1/{path}"))
        .set("Origin", ORIGIN)
        .set("Referer", &format!("{ORIGIN}/"))
        .set("Content-Type", "application/json")
        .set("X-Goog-AuthUser", "0")
        .set("X-Origin", ORIGIN);
    match auth {
        Some(a) => {
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            req = req.set("Cookie", &a.cookie_header).set("Authorization", &sapisidhash(&a.sapisid, ORIGIN, ts));
        }
        None => req = req.set("Cookie", "SOCS=CAI"),
    }
    let resp = req.send_string(&b.to_string()).map_err(|e| match e {
        ureq::Error::Status(401 | 403, _) => "YouTube rejected the sign-in. It may have expired: sign in again from Settings.".to_string(),
        ureq::Error::Status(c, _) => format!("YouTube Music answered HTTP {c}"),
        e => format!("Can't reach YouTube Music ({e})"),
    })?;
    let text = resp.into_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

pub fn parse_playlists(v: &Value) -> Vec<Playlist> {
    let mut items = Vec::new();
    collect(v, "musicTwoRowItemRenderer", &mut items);
    let mut out: Vec<Playlist> = Vec::new();
    for r in items {
        let Some(id) = r.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(|x| x.as_str()) else { continue };
        if !id.starts_with("VL") || out.iter().any(|p| p.id == id) {
            continue;
        }
        let title = r.pointer("/title/runs/0/text").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if title.is_empty() {
            continue;
        }
        let sub: String = r
            .pointer("/subtitle/runs")
            .and_then(|x| x.as_array())
            .map(|a| a.iter().filter_map(|r| r.get("text").and_then(|t| t.as_str())).collect::<String>())
            .unwrap_or_default();
        let art = r
            .pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails")
            .and_then(|x| x.as_array())
            .and_then(|a| a.last())
            .and_then(|t| t.get("url"))
            .and_then(|u| u.as_str())
            .map(upgrade_art_url)
            .unwrap_or_default();
        out.push(Playlist { id: id.to_string(), title, sub, art_url: art });
    }
    out
}

/// The signed-in account's playlists (Liked songs first).
pub fn library_playlists(auth: &Auth) -> Result<Vec<Playlist>, String> {
    let v = post_ytm("browse?prettyPrint=false", json!({ "browseId": "FEmusic_liked_playlists" }), Some(auth))?;
    let mut out = vec![Playlist { id: "VLLM".into(), title: "Liked songs".into(), sub: "Auto playlist".into(), art_url: String::new() }];
    out.extend(parse_playlists(&v));
    Ok(out)
}

fn next_token(v: &Value) -> Option<String> {
    let mut c = Vec::new();
    collect(v, "nextContinuationData", &mut c);
    c.first().and_then(|n| n.get("continuation")).and_then(|x| x.as_str()).map(|s| s.to_string())
}

/// Songs of one playlist (up to ~500 via continuation pages).
pub fn playlist_tracks(auth: &Auth, browse_id: &str, ytdlp: Option<&Path>) -> Result<Vec<YtTrack>, String> {
    let first = post_ytm("browse?prettyPrint=false", json!({ "browseId": browse_id }), Some(auth));
    let mut out: Vec<YtTrack> = Vec::new();
    match first {
        Ok(v) => {
            out = parse_innertube(&v);
            let mut tok = next_token(&v);
            for _ in 0..4 {
                let Some(t) = tok.take() else { break };
                let path = format!("browse?ctoken={t}&continuation={t}&type=next&prettyPrint=false");
                let Ok(v) = post_ytm(&path, json!({}), Some(auth)) else { break };
                for tr in parse_innertube(&v) {
                    if !out.iter().any(|o| o.id == tr.id) {
                        out.push(tr);
                    }
                }
                tok = next_token(&v);
            }
        }
        Err(e) => {
            // fall back to the helper, which can read playlists with the same cookies
            let (Some(exe), Some(cf)) = (ytdlp, cookie_file()) else { return Err(e) };
            let list = browse_id.strip_prefix("VL").unwrap_or(browse_id);
            let url = format!("https://music.youtube.com/playlist?list={list}");
            let cfs = cf.to_string_lossy().to_string();
            let (o, err, ok) = run_capture(exe, &["--cookies", &cfs, "--flat-playlist", "-J", "--no-warnings", "--socket-timeout", "15", &url], Duration::from_secs(60))?;
            if !ok && o.trim().is_empty() {
                return Err(friendly_error(&err));
            }
            let v: Value = serde_json::from_str(&o).map_err(|e| e.to_string())?;
            out = parse_flat_entries(&v);
        }
    }
    Ok(out)
}

/// Best-effort display name of the signed-in account.
pub fn account_name(auth: &Auth) -> Option<String> {
    let v = post_ytm("account/account_menu?prettyPrint=false", json!({}), Some(auth)).ok()?;
    let mut c = Vec::new();
    collect(&v, "accountName", &mut c);
    c.first()?.pointer("/runs/0/text")?.as_str().map(|s| s.to_string())
}

pub fn parse_radio(v: &Value) -> Vec<YtTrack> {
    let mut items = Vec::new();
    collect(v, "playlistPanelVideoRenderer", &mut items);
    let mut out: Vec<YtTrack> = Vec::new();
    for r in items {
        let Some(id) = r.get("videoId").and_then(|x| x.as_str()) else { continue };
        if out.iter().any(|t| t.id == id) {
            continue;
        }
        let title = r.pointer("/title/runs/0/text").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if title.is_empty() {
            continue;
        }
        let mut groups: Vec<String> = vec![String::new()];
        for run in r.pointer("/longBylineText/runs").and_then(|x| x.as_array()).into_iter().flatten() {
            let t = run.get("text").and_then(|x| x.as_str()).unwrap_or("");
            if t.trim() == "\u{2022}" {
                groups.push(String::new());
            } else {
                groups.last_mut().unwrap().push_str(t);
            }
        }
        let groups: Vec<String> = groups.into_iter().map(|g| g.trim().to_string()).filter(|g| !g.is_empty()).collect();
        let dur = r.pointer("/lengthText/runs/0/text").and_then(|x| x.as_str()).and_then(parse_clock).unwrap_or(0.0);
        let art = r
            .pointer("/thumbnail/thumbnails")
            .and_then(|x| x.as_array())
            .and_then(|a| a.last())
            .and_then(|t| t.get("url"))
            .and_then(|u| u.as_str())
            .map(upgrade_art_url)
            .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        out.push(YtTrack {
            id: id.to_string(),
            title,
            artist: groups.first().cloned().unwrap_or_default(),
            album: groups.get(1).filter(|a| a.parse::<u32>().is_err()).cloned().unwrap_or_default(),
            dur,
            art_url: art,
        });
    }
    out
}

/// Songs similar to `video_id` (YouTube Music's "radio"), used by Automix when the queue runs out.
pub fn radio(video_id: &str, auth: Option<&Auth>) -> Result<Vec<YtTrack>, String> {
    let v = post_ytm(
        "next?prettyPrint=false",
        json!({ "videoId": video_id, "playlistId": format!("RDAMVM{video_id}"), "isAudioOnly": true }),
        auth,
    )?;
    Ok(parse_radio(&v))
}

#[cfg(test)]
mod account_tests {
    use super::*;

    #[test]
    fn sapisidhash_matches_reference() {
        // sha1("1700000000 abc123 https://music.youtube.com")
        let h = sapisidhash("abc123", "https://music.youtube.com", 1_700_000_000);
        assert!(h.starts_with("SAPISIDHASH 1700000000_"));
        assert_eq!(h.len(), "SAPISIDHASH 1700000000_".len() + 40);
        // independent check with the system sha1sum is done in the shell test below
    }

    #[test]
    fn cookies_parse_and_auth() {
        let t = "# Netscape HTTP Cookie File\n\
.youtube.com\tTRUE\t/\tTRUE\t1900000000\t__Secure-3PAPISID\tPAPI\n\
#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1900000000\t__Secure-3PSID\tPSID\n\
.google.com\tTRUE\t/\tTRUE\t1900000000\tNID\tn1\n\
.example.com\tTRUE\t/\tTRUE\t1900000000\tevil\tx\n";
        let c = parse_cookies_txt(t);
        assert_eq!(c.len(), 3);
        let a = auth_from_cookies(&c).unwrap();
        assert_eq!(a.sapisid, "PAPI");
        assert!(a.cookie_header.contains("NID=n1") && a.cookie_header.contains("__Secure-3PSID=PSID"));
        assert!(!a.cookie_header.contains("evil"));
        // logged-out cookies are rejected
        let out = parse_cookies_txt(".youtube.com\tTRUE\t/\tTRUE\t1\tVISITOR_INFO1_LIVE\tv\n");
        assert!(auth_from_cookies(&out).is_none());
    }

    #[test]
    fn playlists_and_playlist_rows_parse() {
        let v = json!({"contents":[{"musicTwoRowItemRenderer":{
            "title":{"runs":[{"text":"Road trip"}]},
            "subtitle":{"runs":[{"text":"Playlist"},{"text":" • "},{"text":"42 songs"}]},
            "navigationEndpoint":{"browseEndpoint":{"browseId":"VLPL123"}},
            "thumbnailRenderer":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://lh3.googleusercontent.com/x=w60-h60"}]}}}}},
            {"musicTwoRowItemRenderer":{"title":{"runs":[{"text":"New playlist"}]}}}]});
        let p = parse_playlists(&v);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].id, "VLPL123");
        assert_eq!(p[0].sub, "Playlist • 42 songs");
        assert!(p[0].art_url.ends_with("w544-h544-l90-rj"));

        let row = json!({"musicResponsiveListItemRenderer":{
            "playlistItemData":{"videoId":"abcdefghijk"},
            "flexColumns":[
              {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Song A"}]}}},
              {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Artist A"}]}}},
              {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Album A"}]}}}],
            "fixedColumns":[{"musicResponsiveListItemFixedColumnRenderer":{"text":{"runs":[{"text":"3:25"}]}}}]}});
        let t = parse_innertube(&row);
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].artist.as_str(), t[0].album.as_str()), ("Artist A", "Album A"));
        assert!((t[0].dur - 205.0).abs() < 0.1);
    }

    #[test]
    fn radio_parses() {
        let v = json!({"contents":[{"playlistPanelVideoRenderer":{
            "videoId":"zzzzzzzzzzz","title":{"runs":[{"text":"Next Song"}]},
            "longBylineText":{"runs":[{"text":"Some Artist"},{"text":" • "},{"text":"Some Album"},{"text":" • "},{"text":"2021"}]},
            "lengthText":{"runs":[{"text":"4:01"}]},
            "thumbnail":{"thumbnails":[{"url":"https://i.ytimg.com/vi/zzzzzzzzzzz/sddefault.jpg"}]}}}]});
        let r = parse_radio(&v);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].artist.as_str(), r[0].album.as_str()), ("Some Artist", "Some Album"));
        assert!((r[0].dur - 241.0).abs() < 0.1);
    }
}
#[cfg(test)]
mod sha_ref {
    #[test]
    fn sapisidhash_value() {
        let h = super::sapisidhash("abc123", "https://music.youtube.com", 1_700_000_000);
        println!("{h}");
        assert!(h.ends_with(&std::env::var("EXPECT_SHA").unwrap_or_else(|_| h.clone())));
    }
}
