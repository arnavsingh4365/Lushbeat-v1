#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]
mod anim;
mod audio;
mod draw;
mod glass;
mod library;
mod settings;
mod stream;
mod text;
mod ui;
mod yt;

use rayon::prelude::*;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};
use ui::App;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{CursorIcon, Theme, Window, WindowId};

struct Runner {
    window: Option<Arc<Window>>,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    app: Option<App>,
    last: Instant,
    next_frame: Instant,
    focused: bool,
    hand: bool,
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Lushbeat")
            .with_inner_size(LogicalSize::new(1280.0, 820.0))
            .with_min_inner_size(LogicalSize::new(900.0, 600.0))
            .with_theme(Some(Theme::Dark));
        let window = Arc::new(el.create_window(attrs).expect("window"));
        let ctx = softbuffer::Context::new(window.clone()).expect("ctx");
        let surface = softbuffer::Surface::new(&ctx, window.clone()).expect("surface");
        let sz = window.inner_size();
        self.app = Some(App::new(sz.width, sz.height, window.scale_factor() as f32));
        self.surface = Some(surface);
        self.window = Some(window);
        self.last = Instant::now();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        let (Some(win), Some(app)) = (self.window.clone(), self.app.as_mut()) else { return };
        if matches!(ev, WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::KeyboardInput { .. }) {
            self.next_frame = Instant::now(); // react to input on the very next tick
        }
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Focused(f) => self.focused = f,
            WindowEvent::Resized(sz) => {
                app.resize(sz.width, sz.height, win.scale_factor() as f32);
                win.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let sz = win.inner_size();
                app.resize(sz.width, sz.height, win.scale_factor() as f32);
            }
            WindowEvent::CursorMoved { position, .. } => app.mouse_move(position.x as f32, position.y as f32),
            WindowEvent::CursorLeft { .. } => app.mouse_move(-1.0, -1.0),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => app.mouse_down(),
                ElementState::Released => app.mouse_up(),
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 80.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                app.wheel(dy);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => app.key(&event),
            WindowEvent::DroppedFile(p) => app.add_path(p),
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last).as_secs_f32().min(0.1);
                self.last = now;
                app.update(dt);
                app.render();
                if let Some(surface) = self.surface.as_mut() {
                    let (w, h) = (app.w, app.h);
                    if let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) {
                        let _ = surface.resize(nw, nh);
                        if let Ok(mut buf) = surface.buffer_mut() {
                            let src = app.cv.frame.data();
                            buf.par_iter_mut().zip(src.par_chunks_exact(4)).for_each(|(d, s)| {
                                *d = (s[0] as u32) << 16 | (s[1] as u32) << 8 | s[2] as u32;
                            });
                            let _ = buf.present();
                        }
                    }
                }
                let want_hand = app.hover.is_some();
                if want_hand != self.hand {
                    self.hand = want_hand;
                    win.set_cursor(if want_hand { CursorIcon::Pointer } else { CursorIcon::Default });
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let (Some(win), Some(app)) = (self.window.as_ref(), self.app.as_ref()) else { return };
        let interval = if !self.focused {
            Duration::from_millis(66)
        } else if app.busy() {
            Duration::from_millis(14)
        } else {
            Duration::from_millis(33)
        };
        let now = Instant::now();
        if now >= self.next_frame {
            win.request_redraw();
            self.next_frame = now + interval;
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}

fn has_flag(f: &str) -> bool {
    std::env::args().any(|a| a == f)
}

fn parse_args() -> (Option<String>, bool, f32, bool, String) {
    let a: Vec<String> = std::env::args().collect();
    let mut shot = None;
    let (mut np, mut t, mut selftest, mut page) = (false, 6.0f32, false, String::from("home"));
    let mut i = 1;
    while i < a.len() {
        match a[i].as_str() {
            "--screenshot" => {
                shot = a.get(i + 1).cloned();
                i += 1;
            }
            "--np" => np = true,
            "--t" => {
                t = a.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(6.0);
                i += 1;
            }
            "--page" => {
                page = a.get(i + 1).cloned().unwrap_or_default();
                i += 1;
            }
            "--selftest" => selftest = true,
            _ => {}
        }
        i += 1;
    }
    (shot, np, t, selftest, page)
}

fn main() {
    let (shot, np, t, selftest, page) = parse_args();
    if let Some(i) = std::env::args().position(|a| a == "--streamtest") {
        // --streamtest <url>: open a progressive HTTP source and decode it, then seek
        let url = std::env::args().nth(i + 1).unwrap_or_default();
        let gen = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1));
        let t0 = Instant::now();
        let src = match stream::HttpSource::open(&url, vec![], 1, gen) {
            Ok(s) => s,
            Err(e) => return println!("open failed: {e}"),
        };
        let mut d = match audio::Dec::open_source(Box::new(src), "m4a") {
            Some(d) => d,
            None => return println!("decode: unsupported"),
        };
        println!("opened in {:?}: {} Hz, {} ch", t0.elapsed(), d.rate, d.ch);
        let (mut buf, mut frames) = (Vec::new(), 0usize);
        while d.next(&mut buf) {
            frames += buf.len() / d.ch;
            buf.clear();
        }
        println!("decoded {:.2}s", frames as f32 / d.rate as f32);
        println!("seek(2.0): {}", d.seek(2.0));
        let mut n = 0;
        while d.next(&mut buf) {
            n += buf.len() / d.ch;
            buf.clear();
        }
        println!("after seek: {:.2}s remain", n as f32 / d.rate as f32);
        return;
    }
    if selftest {
        let f = std::env::args().last().unwrap_or_default();
        let path = std::path::Path::new(&f);
        let meta = audio::read_meta(path, true);
        match meta {
            Some(m) => println!("meta: '{}' / '{}' / '{}' dur={:.2}s art={}", m.title, m.artist, m.album, m.duration, m.art.is_some()),
            None => println!("meta: unreadable"),
        }
        if let Some(mut d) = audio::Dec::open(path) {
            let mut buf = Vec::new();
            let mut frames = 0usize;
            while d.next(&mut buf) {
                frames += buf.len() / d.ch;
                buf.clear();
            }
            println!("decoded {} frames @ {} Hz, {} ch => {:.2}s", frames, d.rate, d.ch, frames as f32 / d.rate as f32);
            if d.seek(1.0) {
                let mut n = 0;
                while d.next(&mut buf) {
                    n += buf.len() / d.ch;
                    buf.clear();
                }
                println!("after seek(1.0s): {} frames remain", n);
            }
        } else {
            println!("decode: failed to open");
        }
        return;
    }
    if has_flag("--bench") {
        let mut app = App::demo(1280, 820, 1.0);
        app.play_idx_demo(3);
        if page == "stream" {
            app.demo_stream(Some(1));
        }
        if np {
            app.open_np_demo();
        }
        for _ in 0..90 {
            app.update(1.0 / 60.0);
            app.render();
        }
        let t0 = Instant::now();
        let n = 120;
        for _ in 0..n {
            app.update(1.0 / 60.0);
            app.render();
        }
        println!("{:.2} ms/frame", t0.elapsed().as_secs_f32() * 1000.0 / n as f32);
        return;
    }
    if let Some(out) = shot {
        let (w, h) = (1280u32, 820u32);
        let mut app = App::demo(w, h, 1.0);
        if has_flag("--helper-missing") {
            app.set_helper_missing_demo();
        }
        if page == "stream" || has_flag("--yt") {
            app.demo_stream(if has_flag("--playing") || np { Some(1) } else { None });
        } else {
            app.play_idx_demo(3);
        }
        match page.as_str() {
            "library" => app.set_page_demo(ui::Page::Library),
            "search" => app.set_page_demo(ui::Page::Search),
            "settings" => app.set_page_demo(ui::Page::Settings),
            _ => {}
        }
        if has_flag("--signed") {
            app.demo_account();
        }
        let dt = 1.0 / 60.0;
        app.render();
        for _ in 0..30 {
            app.update(dt);
        }
        if np {
            app.open_np_demo();
        }
        let frames = (t * 60.0) as usize;
        for _ in 0..frames {
            app.update(dt);
        }
        app.render();
        app.cv.frame.save_png(&out).expect("png");
        println!("wrote {out}");
        return;
    }
    let el = EventLoop::new().expect("event loop");
    let mut r = Runner {
        window: None,
        surface: None,
        app: None,
        last: Instant::now(),
        next_frame: Instant::now(),
        focused: true,
        hand: false,
    };
    el.run_app(&mut r).expect("run");
}
