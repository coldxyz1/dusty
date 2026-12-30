//! Resolution-independent marks, pictograms and charts drawn with the UI.
use crate::{
    clean::Spot,
    model::Kind,
    theme::{self, Palette},
};
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::StrokeKind, vec2};
use std::f32::consts::{FRAC_PI_2, TAU};

pub fn brand(p: &Painter, c: Pos2) {
    for (x, y, w, h, tint) in [
        (-7., 0., 13., 28., theme::paint(Kind::Game)),
        (8., -6., 11., 16., theme::paint(Kind::Video)),
        (8., 9., 11., 10., theme::paint(Kind::Archive)),
    ] {
        p.rect_filled(Rect::from_center_size(c + vec2(x, y), vec2(w, h)), 4, tint);
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Map,
    Spark,
    Drive,
    Sun,
    Moon,
    Globe,
    Game,
    Grid,
    Play,
    Box,
    File,
    Bin,
    Code,
    Alert,
    Search,
}
impl From<Kind> for Icon {
    fn from(k: Kind) -> Self {
        match k {
            Kind::Game => Self::Game,
            Kind::App => Self::Grid,
            Kind::Video => Self::Play,
            Kind::Archive => Self::Box,
            Kind::Other => Self::File,
        }
    }
}

pub fn category(s: Spot) -> (Icon, Color32) {
    match s {
        Spot::RecycleBin => (Icon::Bin, theme::paint(Kind::Other)),
        Spot::Temp => (Icon::File, theme::paint(Kind::Game)),
        Spot::Browsers => (Icon::Globe, theme::paint(Kind::App)),
        Spot::Shaders => (Icon::Grid, theme::paint(Kind::Video)),
        Spot::Packages => (Icon::Code, theme::paint(Kind::Archive)),
        Spot::Crashes => (Icon::Alert, Color32::from_rgb(248, 191, 73)),
    }
}

pub fn icon(p: &Painter, c: Pos2, kind: Icon, color: Color32, scale: f32) {
    let at = |x, y| c + vec2(x, y) * scale;
    let pen = Stroke::new(1.65 * scale, color);
    let line = |pts: &[(f32, f32)]| p.line(pts.iter().map(|&(x, y)| at(x, y)).collect(), pen);
    let rect = |x, y, w, h, r: u8| {
        p.rect_stroke(Rect::from_center_size(at(x, y), vec2(w, h) * scale), r, pen, StrokeKind::Middle);
    };
    let circle = |x, y, r| {
        p.circle_stroke(at(x, y), r * scale, pen);
    };
    match kind {
        Icon::Drive => {
            rect(0., 3.5, 18., 7., 3);
            line(&[(-9., 2.), (-6., -6.), (-5., -7.), (5., -7.), (6., -6.), (9., 2.)]);
            p.circle_filled(at(5., 3.5), scale, color);
        }
        Icon::Map => {
            rect(0., 0., 16., 16., 3);
            line(&[(-1., -8.), (-1., 8.)]);
            line(&[(-1., 1.), (8., 1.)]);
        }
        Icon::Globe => {
            circle(0., 0., 8.);
            line(&[(-8., 0.), (8., 0.)]);
            p.line(
                (0..=32)
                    .map(|i| {
                        let a = i as f32 * TAU / 32.;
                        at(3.5 * a.cos(), 8. * a.sin())
                    })
                    .collect(),
                pen,
            );
        }
        Icon::Search => {
            circle(-1.5, -1.5, 6.);
            line(&[(3., 3.), (8., 8.)]);
        }
        Icon::Spark => {
            line(&[
                (-2., -7.),
                (0., -1.),
                (6., 1.),
                (0., 3.),
                (-2., 9.),
                (-4., 3.),
                (-10., 1.),
                (-4., -1.),
                (-2., -7.),
            ]);
            line(&[(6., -9.), (6., -4.)]);
            line(&[(3.5, -6.5), (8.5, -6.5)]);
        }
        Icon::Sun => {
            circle(0., 0., 4.);
            for i in 0..8 {
                let v = Vec2::angled(i as f32 * TAU / 8.) * scale;
                p.line_segment([c + v * 6.6, c + v * 8.6], pen);
            }
        }
        Icon::Moon => {
            line(&[
                (7.8, 2.),
                (6., 5.4),
                (3., 7.5),
                (-1., 8.),
                (-5., 6.4),
                (-7.6, 3.),
                (-8., -1.),
                (-6.3, -5.),
                (-3., -7.5),
                (0., -8.),
                (-1., -5.),
                (-0.2, -1.8),
                (2., 1.),
                (5., 2.),
                (7.8, 2.),
            ]);
        }
        Icon::Game => {
            line(&[
                (-9., 4.),
                (-7.5, -3.5),
                (-6., -5.5),
                (-4., -6.),
                (4., -6.),
                (6., -5.5),
                (7.5, -3.5),
                (9., 4.),
                (8., 6.),
                (6., 6.),
                (3., 3.),
                (-3., 3.),
                (-6., 6.),
                (-8., 6.),
                (-9., 4.),
            ]);
            line(&[(-6., -1.), (-2., -1.)]);
            line(&[(-4., -3.), (-4., 1.)]);
            p.circle_filled(at(3., 0.), scale, color);
            p.circle_filled(at(5., -2.), scale, color);
        }
        Icon::Grid => {
            for x in [-4.6, 4.6] {
                for y in [-4.6, 4.6] {
                    rect(x, y, 6., 6., 1);
                }
            }
        }
        Icon::Play => {
            rect(0., 0., 18., 14., 3);
            p.add(Shape::convex_polygon(vec![at(-2., -3.5), at(3.5, 0.), at(-2., 3.5)], color, Stroke::NONE));
        }
        Icon::Box => {
            rect(0., 2.5, 14., 10., 2);
            rect(0., -5., 17., 5., 1);
            line(&[(-2., 1.), (2., 1.)]);
        }
        Icon::File => {
            line(&[(-6., -8.), (2., -8.), (7., -3.), (7., 8.), (-6., 8.), (-6., -8.)]);
            line(&[(2., -8.), (2., -3.), (7., -3.)]);
            line(&[(-3., 2.), (3., 2.)]);
        }
        Icon::Bin => {
            line(&[(-6., -5.), (-5., 8.), (5., 8.), (6., -5.)]);
            line(&[(-8., -5.), (8., -5.)]);
            line(&[(-3., -5.), (-2., -8.), (2., -8.), (3., -5.)]);
            for x in [-2., 2.] {
                line(&[(x, -2.), (x, 5.)]);
            }
        }
        Icon::Code => {
            line(&[(-5., -4.), (-9., 0.), (-5., 4.)]);
            line(&[(5., -4.), (9., 0.), (5., 4.)]);
            line(&[(2., -7.), (-2., 7.)]);
        }
        Icon::Alert => {
            circle(0., 0., 8.);
            line(&[(0., -4.), (0., 1.)]);
            p.circle_filled(at(0., 4.), scale, color);
        }
    }
}

/// Values with zero weight have no arc. A single category gets an unbroken ring.
pub fn ring(p: &Painter, c: Pos2, radius: f32, width: f32, slices: &[(u64, Color32)], base: Color32) {
    let total = slices.iter().map(|s| s.0).sum::<u64>();
    if total == 0 {
        p.circle_stroke(c, radius - width / 2., Stroke::new(width, base));
        return;
    }
    let mut angle = -FRAC_PI_2;
    for &(bytes, color) in slices {
        if bytes == 0 {
            continue;
        }
        let span = TAU * (bytes as f32 / total as f32);
        let gap = if bytes == total { 0. } else { (1.4 / radius).min(span * 0.2) };
        let steps = (span * radius / 3.).ceil().max(2.) as usize;
        p.line(
            (0..=steps)
                .map(|i| c + Vec2::angled(angle + gap + (span - 2. * gap) * i as f32 / steps as f32) * radius)
                .collect(),
            Stroke::new(width, color),
        );
        angle += span;
    }
}

pub fn stack(p: &Painter, c: Pos2, pal: &Palette) {
    for i in [1., 2., 3.] {
        let w = 58. + 30. * i;
        p.line(
            (0..=128)
                .map(|j| {
                    let a = TAU * j as f32 / 128.;
                    c + vec2(w * a.cos(), 16. + w * 0.3 * a.sin())
                })
                .collect(),
            Stroke::new(1., pal.line.gamma_multiply(0.9)),
        );
    }
    for (dy, tint) in
        [(23., theme::paint(Kind::Video)), (1., theme::paint(Kind::App)), (-21., theme::paint(Kind::Game))]
    {
        let a = c + vec2(0., dy);
        for (off, shade) in [(10., 0.38), (7., 0.32), (4., 0.26), (0., 0.)] {
            let at = a + vec2(0., off);
            let fill = tint.lerp_to_gamma(theme::PRINT, shade);
            let points =
                [(-52., -2.), (-4., -23.), (4., -23.), (52., -2.), (52., 2.), (4., 23.), (-4., 23.), (-52., 2.)];
            p.add(Shape::convex_polygon(
                points.into_iter().map(|(x, y)| at + vec2(x, y)).collect(),
                fill,
                Stroke::new(3., fill),
            ));
        }
        for i in 0..3 {
            p.circle_filled(a + vec2(16. + 6. * i as f32, 23. - 2.6 * i as f32), 1.6, Color32::WHITE);
        }
    }
    for (x, y, k, col) in [
        (-79., -14., 1.05, pal.glow),
        (72., -30., 1.3, theme::paint(Kind::Video)),
        (97., 4., 0.7, pal.glow),
        (-114., 16., 0.6, theme::paint(Kind::App)),
    ] {
        icon(p, c + vec2(x, y), Icon::Spark, col, k);
    }
}
