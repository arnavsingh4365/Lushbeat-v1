//! Progressive HTTP audio source.
//!
//! A background thread downloads the file in `Range` chunks into memory while the decoder
//! reads from it. Reads block until the bytes they need have arrived, so playback can start
//! after the first chunk and seeking anywhere simply waits for that region to be fetched.
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use symphonia::core::io::MediaSource;

const FIRST_CHUNK: u64 = 512 * 1024;
const CHUNK: u64 = 2 * 1024 * 1024;
const MAX_BYTES: u64 = 400 * 1024 * 1024;
pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

struct St {
    buf: Vec<u8>,
    total: Option<u64>,
    done: bool,
    err: Option<String>,
}

struct Shared {
    st: Mutex<St>,
    cv: Condvar,
}

pub struct HttpSource {
    sh: Arc<Shared>,
    pos: u64,
    gen: u64,
    cur_gen: Arc<AtomicU64>,
}

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent(UA)
        .build()
}

fn request(
    ag: &ureq::Agent,
    url: &str,
    headers: &[(String, String)],
    range: Option<(u64, u64)>,
) -> Result<ureq::Response, String> {
    let mut r = ag.get(url);
    for (k, v) in headers {
        let kl = k.to_ascii_lowercase();
        if matches!(kl.as_str(), "range" | "host" | "accept-encoding" | "content-length" | "connection") {
            continue;
        }
        r = r.set(k, v);
    }
    if let Some((a, b)) = range {
        r = r.set("Range", &format!("bytes={a}-{b}"));
    }
    match r.call() {
        Ok(resp) => Ok(resp),
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code}")),
        Err(e) => Err(format!("network error: {e}")),
    }
}

/// Parses `Content-Range: bytes a-b/total`.
fn content_range_total(resp: &ureq::Response) -> Option<u64> {
    let h = resp.header("Content-Range")?;
    h.rsplit('/').next()?.trim().parse().ok()
}

impl HttpSource {
    /// Performs the first request synchronously (so errors surface immediately and the total
    /// length is known), then keeps downloading in the background.
    pub fn open(url: &str, headers: Vec<(String, String)>, gen: u64, cur_gen: Arc<AtomicU64>) -> Result<HttpSource, String> {
        let ag = agent();
        let first = request(&ag, url, &headers, Some((0, FIRST_CHUNK - 1)))?;
        let partial = first.status() == 206;
        let total = if partial {
            content_range_total(&first)
        } else {
            first.header("Content-Length").and_then(|s| s.trim().parse().ok())
        };
        if let Some(t) = total {
            if t > MAX_BYTES {
                return Err("stream is too large".into());
            }
        }
        let sh = Arc::new(Shared {
            st: Mutex::new(St {
                buf: Vec::with_capacity(total.unwrap_or(4 << 20) as usize),
                total,
                done: false,
                err: None,
            }),
            cv: Condvar::new(),
        });
        {
            let sh = sh.clone();
            let url = url.to_string();
            let cg = cur_gen.clone();
            std::thread::spawn(move || download(ag, url, headers, sh, first, partial, gen, cg));
        }
        Ok(HttpSource { sh, pos: 0, gen, cur_gen })
    }
}

fn fail(sh: &Shared, msg: String) {
    let mut st = sh.st.lock().unwrap();
    st.err = Some(msg);
    sh.cv.notify_all();
}

fn pump(resp: ureq::Response, sh: &Shared, gen: u64, cur_gen: &AtomicU64) -> Result<(), String> {
    let mut rd = resp.into_reader();
    let mut tmp = vec![0u8; 64 * 1024];
    loop {
        if cur_gen.load(Ordering::Relaxed) != gen {
            return Err("cancelled".into());
        }
        let n = rd.read(&mut tmp).map_err(|e| format!("download interrupted: {e}"))?;
        if n == 0 {
            return Ok(());
        }
        let mut st = sh.st.lock().unwrap();
        st.buf.extend_from_slice(&tmp[..n]);
        if st.buf.len() as u64 > MAX_BYTES {
            return Err("stream is too large".into());
        }
        sh.cv.notify_all();
    }
}

fn download(
    ag: ureq::Agent,
    url: String,
    headers: Vec<(String, String)>,
    sh: Arc<Shared>,
    first: ureq::Response,
    partial: bool,
    gen: u64,
    cur_gen: Arc<AtomicU64>,
) {
    if let Err(e) = pump(first, &sh, gen, &cur_gen) {
        return fail(&sh, e);
    }
    if !partial {
        // server ignored Range and sent the whole file
        let mut st = sh.st.lock().unwrap();
        st.done = true;
        sh.cv.notify_all();
        return;
    }
    loop {
        let (have, total) = {
            let st = sh.st.lock().unwrap();
            (st.buf.len() as u64, st.total)
        };
        match total {
            Some(t) if have >= t => break,
            None => break,
            _ => {}
        }
        let end = have + CHUNK - 1;
        let resp = match request(&ag, &url, &headers, Some((have, end))) {
            Ok(r) => r,
            Err(e) => return fail(&sh, e),
        };
        if resp.status() != 206 {
            return fail(&sh, "server stopped honouring range requests".into());
        }
        let before = have;
        if let Err(e) = pump(resp, &sh, gen, &cur_gen) {
            return fail(&sh, e);
        }
        if sh.st.lock().unwrap().buf.len() as u64 == before {
            return fail(&sh, "stream ended early".into());
        }
    }
    let mut st = sh.st.lock().unwrap();
    st.done = true;
    sh.cv.notify_all();
}

impl Read for HttpSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut st = self.sh.st.lock().unwrap();
        loop {
            if self.cur_gen.load(Ordering::Relaxed) != self.gen {
                return Err(io::Error::new(io::ErrorKind::Other, "cancelled"));
            }
            let have = st.buf.len() as u64;
            if self.pos < have {
                let n = out.len().min((have - self.pos) as usize);
                let s = self.pos as usize;
                out[..n].copy_from_slice(&st.buf[s..s + n]);
                self.pos += n as u64;
                return Ok(n);
            }
            if st.done {
                return Ok(0);
            }
            if let Some(e) = &st.err {
                return Err(io::Error::new(io::ErrorKind::Other, e.clone()));
            }
            st = self.sh.cv.wait_timeout(st, Duration::from_millis(100)).unwrap().0;
        }
    }
}

impl Seek for HttpSource {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let total = self.sh.st.lock().unwrap().total;
        let np = match to {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
            SeekFrom::End(d) => match total {
                Some(t) => t as i128 + d as i128,
                None => return Err(io::Error::new(io::ErrorKind::Unsupported, "unknown length")),
            },
        };
        if np < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        self.pos = np as u64;
        Ok(self.pos)
    }
}

impl MediaSource for HttpSource {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        self.sh.st.lock().unwrap().total
    }
}
