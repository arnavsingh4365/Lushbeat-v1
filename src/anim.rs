//! Spring physics + easing helpers. Every moving thing in the UI is driven by one of these.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub target: f32,
    pub k: f32,
    pub d: f32,
}

impl Spring {
    pub fn new(x: f32) -> Self {
        Self { x, v: 0.0, target: x, k: 170.0, d: 24.0 }
    }
    pub fn tuned(x: f32, k: f32, d: f32) -> Self {
        Self { x, v: 0.0, target: x, k, d }
    }
    pub fn set(&mut self, t: f32) {
        self.target = t;
    }
    pub fn snap(&mut self, t: f32) {
        self.x = t;
        self.v = 0.0;
        self.target = t;
    }
    pub fn step(&mut self, dt: f32) {
        let dt = dt.min(0.05);
        let n = ((dt / 0.004).ceil() as i32).max(1);
        let h = dt / n as f32;
        for _ in 0..n {
            let a = -self.k * (self.x - self.target) - self.d * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
    }
    pub fn settled(&self) -> bool {
        (self.x - self.target).abs() < 0.0008 && self.v.abs() < 0.01
    }
}

pub fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp01((x - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
}
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t).powi(3)
}
/// Exponential smoothing that is independent of frame rate.
pub fn damp(cur: f32, target: f32, rate: f32, dt: f32) -> f32 {
    cur + (target - cur) * (1.0 - (-rate * dt).exp())
}
