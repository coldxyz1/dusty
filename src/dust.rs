//! The dust: a layer that settles on whatever hasn't been used, and that the pointer wipes away.

use eframe::egui::{
    Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, Shape, TextureFilter, TextureHandle, TextureOptions,
    TextureWrapMode, Vec2, epaint::Vertex, pos2, vec2,
};

const CELL: f32 = 12.0;
/// One repeat of the texture, in points.
const REPEAT: f32 = 230.0;
const REACH: f32 = 62.0;
/// How long a wiped patch takes to be covered again.
const SETTLE: f32 = 3.5;

pub struct Dust {
    texture: TextureHandle,
    /// How clean each grid point is, from 0 to 1.
    clean: Vec<f32>,
    columns: usize,
    rows: usize,
    last: Option<Pos2>,
    pub still: bool,
}

impl Dust {
    pub fn new(ctx: &Context) -> Dust {
        let options = TextureOptions {
            magnification: TextureFilter::Linear,
            minification: TextureFilter::Linear,
            wrap_mode: TextureWrapMode::Repeat,
            mipmap_mode: None,
        };
        Dust {
            texture: ctx.load_texture("dust", texture(256), options),
            clean: Vec::new(),
            columns: 0,
            rows: 0,
            last: None,
            still: crate::platform::prefers_still(),
        }
    }

    /// Moves the wiped patches on by one frame. Call once per frame, before [`Dust::cover`].
    pub fn sweep(&mut self, ctx: &Context, area: Rect, pointer: Option<Pos2>) {
        let (columns, rows) = ((area.width() / CELL) as usize + 2, (area.height() / CELL) as usize + 2);
        if (columns, rows) != (self.columns, self.rows) {
            (self.columns, self.rows) = (columns, rows);
            self.clean = vec![0.0; columns * rows];
        }
        let fade = ctx.input(|i| i.stable_dt).min(0.1) / SETTLE;
        let mut awake = false;
        for c in &mut self.clean {
            *c = (*c - fade).max(0.0);
            awake |= *c > 0.0;
        }
        let pointer = pointer.filter(|p| area.contains(*p));
        if let Some(to) = pointer {
            // Follow the whole stroke, or a quick swipe would leave a dotted trail.
            let from = self.last.unwrap_or(to);
            for row in 0..rows {
                for column in 0..columns {
                    let at = area.min + vec2(column as f32, row as f32) * CELL;
                    let near = 1.0 - (distance_to_segment(at, from, to) / REACH).min(1.0);
                    let c = &mut self.clean[row * columns + column];
                    *c = c.max((near * 1.9).min(1.0));
                }
            }
            awake = true;
        }
        self.last = pointer;
        if awake {
            ctx.request_repaint();
        }
    }

    fn cleanliness(&self, area: Rect, at: Pos2) -> f32 {
        let p = (at - area.min) / CELL;
        let (x, y) = (p.x.max(0.0), p.y.max(0.0));
        let (c, r) = (x as usize, y as usize);
        if c + 1 >= self.columns || r + 1 >= self.rows {
            return 0.0;
        }
        let v = |c: usize, r: usize| self.clean[r * self.columns + c];
        let (fx, fy) = (x.fract(), y.fract());
        (v(c, r) * (1.0 - fx) + v(c + 1, r) * fx) * (1.0 - fy) + (v(c, r + 1) * (1.0 - fx) + v(c + 1, r + 1) * fx) * fy
    }

    /// Covers `rect` with dust `depth` deep (0 to 1), thinner wherever the pointer has been.
    pub fn cover(&self, painter: &Painter, area: Rect, rect: Rect, depth: f32, colour: Color32) {
        self.cover_with(painter, rect, depth, colour, |at| self.cleanliness(area, at));
    }

    /// Like [`Dust::cover`], with something else deciding how clean each spot is.
    pub fn cover_with(&self, painter: &Painter, rect: Rect, depth: f32, colour: Color32, clean: impl Fn(Pos2) -> f32) {
        if depth <= 0.01 || rect.width() < 1.0 || rect.height() < 1.0 {
            return;
        }
        let across = (rect.width() / CELL).ceil().max(1.0) as u32;
        let down = (rect.height() / CELL).ceil().max(1.0) as u32;
        let mut mesh = Mesh::with_texture(self.texture.id());
        for row in 0..=down {
            for column in 0..=across {
                let pos = rect.lerp_inside(vec2(column as f32 / across as f32, row as f32 / down as f32));
                let strength = depth * (1.0 - clean(pos)).clamp(0.0, 1.0);
                mesh.vertices.push(Vertex {
                    pos,
                    uv: pos2(pos.x / REPEAT, pos.y / REPEAT),
                    color: colour.gamma_multiply(strength),
                });
            }
        }
        for row in 0..down {
            for column in 0..across {
                let a = row * (across + 1) + column;
                let b = a + across + 1;
                mesh.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
            }
        }
        painter.add(Shape::mesh(mesh));
    }
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab: Vec2 = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

/// Seamless noise: soft drifts with grit on top. White, so that the vertex colour decides the tint.
fn texture(size: usize) -> ColorImage {
    let hash = |x: usize, y: usize, seed: u32| {
        let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed;
        h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
        ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
    };
    let smooth = |x: usize, y: usize, cells: usize, seed: u32| {
        let scale = cells as f32 / size as f32;
        let (fx, fy) = (x as f32 * scale, y as f32 * scale);
        let (cx, cy) = (fx as usize, fy as usize);
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, ty) = (ease(fx.fract()), ease(fy.fract()));
        let v = |dx, dy| hash((cx + dx) % cells, (cy + dy) % cells, seed);
        (v(0, 0) * (1.0 - tx) + v(1, 0) * tx) * (1.0 - ty) + (v(0, 1) * (1.0 - tx) + v(1, 1) * tx) * ty
    };
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let drift = smooth(x, y, 5, 1) * 0.55 + smooth(x, y, 13, 2) * 0.3 + smooth(x, y, 41, 3) * 0.15;
            let speck = hash(x, y, 7);
            let grit = if speck > 0.985 { 0.4 } else { (speck - 0.5) * 0.16 };
            let a = (0.38 + drift * 0.75 + grit).clamp(0.0, 1.0);
            pixels.push(Color32::from_white_alpha((a * 255.0) as u8));
        }
    }
    ColorImage::new([size, size], pixels)
}

/// Loose specks: they drift through the lamplight, or fly off when something is removed.
#[derive(Default)]
pub struct Specks(Vec<Speck>);

struct Speck {
    at: Pos2,
    speed: Vec2,
    size: f32,
    life: f32,
    colour: Color32,
}

impl Specks {
    /// Throws up a puff over `rect`.
    pub fn puff(&mut self, rect: Rect, colour: Color32) {
        let n = ((rect.area() / 260.0) as usize).clamp(14, 160);
        for i in 0..n {
            let r = |k: u32| random(i as u32 * 7 + k + self.0.len() as u32);
            let at = rect.lerp_inside(vec2(r(1), r(2)));
            let out = (at - rect.center()) * 0.9;
            self.0.push(Speck {
                at,
                speed: out + vec2((r(3) - 0.5) * 90.0, -40.0 - r(4) * 110.0),
                size: 1.5 + r(5) * 4.0,
                life: 0.7 + r(6) * 0.8,
                colour,
            });
        }
    }

    pub fn fly(&mut self, painter: &Painter) {
        let ctx = painter.ctx();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        self.0.retain_mut(|s| {
            s.life -= dt;
            s.speed = s.speed * (1.0 - 1.6 * dt) + vec2(0.0, 60.0 * dt);
            s.at += s.speed * dt;
            painter.circle_filled(s.at, s.size, s.colour.gamma_multiply(s.life.clamp(0.0, 1.0)));
            s.life > 0.0
        });
        if !self.0.is_empty() {
            ctx.request_repaint();
        }
    }
}

/// Repeatable pseudo-random number from 0 to 1.
pub fn random(n: u32) -> f32 {
    let mut h = n.wrapping_mul(0x9E37_79B1) ^ 0x5bd1_e995;
    h = (h ^ (h >> 16)).wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 13)).wrapping_mul(0xC2B2_AE35);
    ((h ^ (h >> 16)) & 0xFF_FFFF) as f32 / 16_777_215.0
}

/// Motes hanging in the light. Positions depend only on the time, so nothing needs storing.
pub fn motes(painter: &Painter, area: Rect, colour: Color32, still: bool) {
    let ctx = painter.ctx();
    let time = if still { 0.0 } else { ctx.input(|i| i.time) as f32 };
    let pointer = ctx.pointer_latest_pos();
    for i in 0..70u32 {
        let r = |k: u32| random(i * 5 + k);
        let slow = 0.004 + r(0) * 0.01;
        let x = (r(1) + time * slow).fract();
        let y = (r(2) + time * slow * 0.45 + (time * (0.15 + r(3) * 0.3) + r(4) * 6.3).sin() * 0.018).rem_euclid(1.0);
        let mut at = area.lerp_inside(vec2(x, y));
        if let Some(p) = pointer.filter(|_| !still) {
            let away = at - p;
            let push = (1.0 - away.length() / 120.0).max(0.0);
            at += away.normalized() * push * push * 46.0;
        }
        let edge = (x.min(1.0 - x) * 9.0).min(1.0) * (y.min(1.0 - y) * 9.0).min(1.0);
        painter.circle_filled(at, 0.8 + r(3) * 2.0, colour.gamma_multiply(edge * (0.12 + r(4) * 0.4)));
    }
    if !still {
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_repeats_without_a_seam() {
        let size = 64;
        let image = texture(size);
        let a = |x: usize, y: usize| image.pixels()[y * size + x].a() as i32;
        let step = |f: &dyn Fn(usize) -> i32| (0..size).map(|i| f(i).abs()).sum::<i32>() / size as i32;
        let seam = step(&|y| a(size - 1, y) - a(0, y));
        let inside = step(&|y| a(31, y) - a(32, y));
        assert!(seam < inside + 22, "{seam} against {inside}");
    }

    #[test]
    fn distance() {
        assert_eq!(distance_to_segment(pos2(5.0, 3.0), pos2(0.0, 0.0), pos2(10.0, 0.0)), 3.0);
        assert_eq!(distance_to_segment(pos2(3.0, 4.0), pos2(0.0, 0.0), pos2(0.0, 0.0)), 5.0);
    }
}
