//! Text rendering with fontdue and a glyph cache. Blends straight into a tiny-skia Pixmap.
//!
//! Light text on a dark ground looks thin when coverage is blended linearly, so coverage goes through a
//! small gamma curve. Letter-spacing ("tracking") is supported for the small caps labels and large titles.
use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use tiny_skia::Pixmap;

pub struct Fonts {
    regular: Font,
    bold: Font,
    cache: HashMap<(bool, char, u16), (Metrics, Vec<u8>)>,
    lut: [f32; 256],
}

impl Fonts {
    pub fn new() -> Self {
        let regular = Font::from_bytes(
            include_bytes!("../assets/Inter-Regular.otf") as &[u8],
            FontSettings::default(),
        )
        .expect("font");
        let bold = Font::from_bytes(
            include_bytes!("../assets/Inter-SemiBold.otf") as &[u8],
            FontSettings::default(),
        )
        .expect("font");
        let mut lut = [0f32; 256];
        for (i, l) in lut.iter_mut().enumerate() {
            *l = (i as f32 / 255.0).powf(0.80);
        }
        Self { regular, bold, cache: HashMap::new(), lut }
    }

    fn glyph(&mut self, ch: char, px: f32, bold: bool) -> &(Metrics, Vec<u8>) {
        let key = (bold, ch, (px * 4.0).round() as u16);
        let (r, b) = (&self.regular, &self.bold);
        self.cache
            .entry(key)
            .or_insert_with(|| if bold { b.rasterize(ch, px) } else { r.rasterize(ch, px) })
    }

    pub fn measure(&mut self, text: &str, px: f32, bold: bool) -> f32 {
        self.measure_ls(text, px, bold, 0.0)
    }

    pub fn measure_ls(&mut self, text: &str, px: f32, bold: bool, ls: f32) -> f32 {
        let mut w = 0.0;
        let mut n = 0;
        for ch in text.chars() {
            w += self.glyph(ch, px, bold).0.advance_width + ls;
            n += 1;
        }
        if n > 0 {
            w -= ls; // no trailing space
        }
        w
    }

    fn fit(&mut self, text: &str, px: f32, bold: bool, max_w: f32, ls: f32) -> String {
        if self.measure_ls(text, px, bold, ls) <= max_w {
            return text.to_string();
        }
        let ell = self.measure_ls("…", px, bold, ls);
        let mut out = String::new();
        let mut w = 0.0;
        for ch in text.chars() {
            let a = self.glyph(ch, px, bold).0.advance_width + ls;
            if w + a + ell > max_w {
                break;
            }
            w += a;
            out.push(ch);
        }
        let out = out.trim_end().to_string();
        out + "…"
    }

    /// Draws `text` with its baseline at `y`. Returns drawn width.
    pub fn draw(
        &mut self,
        pix: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        px: f32,
        bold: bool,
        rgb: [f32; 3],
        alpha: f32,
        max_w: Option<f32>,
    ) -> f32 {
        self.draw_ls(pix, text, x, y, px, bold, rgb, alpha, max_w, 0.0)
    }

    pub fn draw_ls(
        &mut self,
        pix: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        px: f32,
        bold: bool,
        rgb: [f32; 3],
        alpha: f32,
        max_w: Option<f32>,
        ls: f32,
    ) -> f32 {
        if alpha <= 0.003 {
            return 0.0;
        }
        let s = match max_w {
            Some(m) => self.fit(text, px, bold, m, ls),
            None => text.to_string(),
        };
        let (pw, ph) = (pix.width() as i32, pix.height() as i32);
        let col = [rgb[0] * 255.0, rgb[1] * 255.0, rgb[2] * 255.0];
        let mut pen = x;
        let lut = self.lut;
        let mut first = true;
        for ch in s.chars() {
            if !first {
                pen += ls;
            }
            first = false;
            let g = self.glyph(ch, px, bold);
            let (m, bmp) = (g.0, &g.1);
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (y - m.height as f32 - m.ymin as f32).round() as i32;
            let data = pix.data_mut();
            for row in 0..m.height as i32 {
                let py = gy + row;
                if py < 0 || py >= ph {
                    continue;
                }
                for colx in 0..m.width as i32 {
                    let pxl = gx + colx;
                    if pxl < 0 || pxl >= pw {
                        continue;
                    }
                    let c = bmp[(row as usize) * m.width + colx as usize];
                    if c == 0 {
                        continue;
                    }
                    let a = lut[c as usize] * alpha;
                    let i = ((py * pw + pxl) * 4) as usize;
                    for k in 0..3 {
                        data[i + k] = (data[i + k] as f32 * (1.0 - a) + col[k] * a) as u8;
                    }
                }
            }
            pen += m.advance_width;
        }
        pen - x
    }
}
