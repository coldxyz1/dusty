//! The blocks: everything found, each as large as the space it takes, under as much dust as it
//! has gathered. They slide to their new places when the filter changes.

use crate::dust::{Dust, Specks};
use crate::filter::age;
use crate::i18n::Lang;
use crate::model::Item;
use crate::theme::{self, PRINT, Palette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2,
    epaint::StrokeKind, pos2, vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;

/// Beyond this many, blocks get too small to mean anything. The rest share one.
const MOST: usize = 160;
const GAP: f32 = 6.0;
// Windows' own durations: things arrive in 250 ms and leave faster.
const MOVE: f64 = 0.25;
const LEAVE: f64 = 0.167;

/// Splits `area` into rectangles in proportion to `sizes`, which must be in descending order,
/// keeping them as square as they'll go (Bruls, Huizing and van Wijk's squarified treemap).
pub fn layout(sizes: &[f64], area: Rect) -> Vec<Rect> {
    let total: f64 = sizes.iter().sum();
    let mut out = Vec::with_capacity(sizes.len());
    if total <= 0.0 || area.width() <= 0.0 || area.height() <= 0.0 {
        return vec![Rect::from_min_size(area.min, Vec2::ZERO); sizes.len()];
    }
    let scale = area.area() as f64 / total;
    let mut left = area;
    let mut start = 0;
    while start < sizes.len() {
        let short = left.width().min(left.height()).max(0.001) as f64;
        // Add to the row for as long as its worst shape keeps getting better.
        let (mut end, mut sum, mut worst) = (start, 0.0, f64::INFINITY);
        while end < sizes.len() {
            let next = sum + sizes[end] * scale;
            let (big, small) = (sizes[start] * scale, sizes[end] * scale);
            let ratio = (short * short * big / (next * next)).max(next * next / (short * short * small.max(1e-9)));
            if ratio > worst {
                break;
            }
            (worst, sum, end) = (ratio, next, end + 1);
        }
        let last = end == sizes.len();
        let across = left.width() < left.height();
        let depth = if last { if across { left.height() } else { left.width() } } else { (sum / short) as f32 };
        let mut at = left.min;
        for (n, size) in sizes[start..end].iter().enumerate() {
            let share = (size * scale / sum * short) as f32;
            let far = n + 1 == end - start;
            let rect = if across {
                let right = if far { left.right() } else { at.x + share };
                Rect::from_min_max(at, pos2(right, at.y + depth))
            } else {
                let bottom = if far { left.bottom() } else { at.y + share };
                Rect::from_min_max(at, pos2(at.x + depth, bottom))
            };
            if across {
                at.x = rect.right();
            } else {
                at.y = rect.bottom();
            }
            out.push(rect);
        }
        if across {
            left.min.y += depth;
        } else {
            left.min.x += depth;
        }
        start = end;
    }
    out
}

struct Block {
    slot: usize,
    bytes: u64,
    from: Rect,
    to: Rect,
    since: f64,
    colour: Color32,
}

impl Block {
    fn at(&self, time: f64) -> Rect {
        let t = arrive(((time - self.since) / MOVE).clamp(0.0, 1.0) as f32);
        Rect::from_min_max(self.from.min.lerp(self.to.min, t), self.from.max.lerp(self.to.max, t))
    }
}

/// Starts fast and settles gently.
pub fn arrive(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(4)
}

#[derive(Default)]
pub struct Blocks {
    placed: HashMap<PathBuf, Block>,
    leaving: Vec<(Rect, Color32, f64)>,
    /// What the current arrangement was made for.
    shape: Option<(usize, u64, Rect)>,
    pub specks: Specks,
}

pub struct Shown<'a> {
    pub items: &'a [Item],
    /// Indices into `items`, biggest first.
    pub order: &'a [usize],
    pub selected: &'a dyn Fn(&Item) -> bool,
    /// Something pointed at in the list.
    pub hinted: Option<usize>,
    pub now: i64,
    pub lang: Lang,
}

pub struct Touched {
    pub hovered: Option<usize>,
    pub clicked: Option<usize>,
}

impl Blocks {
    /// Where an item's block is, for effects on it.
    pub fn place_of(&self, path: &PathBuf) -> Option<Rect> {
        self.placed.get(path).map(|b| b.to)
    }

    pub fn show(&mut self, ui: &mut Ui, dust: &mut Dust, shown: &Shown) -> Touched {
        let p = Palette::of(ui.ctx());
        let (well, response) = ui.allocate_exact_size(ui.available_size(), Sense::CLICK | Sense::HOVER);
        let painter = ui.painter_at(well);
        painter.rect_filled(well, CornerRadius::same(14), p.well);
        let area = well.shrink(4.0);
        let time = ui.input(|i| i.time);
        self.arrange(shown, area, time, dust.still, p.dust);
        dust.sweep(ui.ctx(), area, response.hover_pos());

        for (rect, colour, since) in &self.leaving {
            let t = ((time - since) / LEAVE).clamp(0.0, 1.0) as f32;
            let rect = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.35 * t));
            painter.rect_filled(rect, round(rect), colour.gamma_multiply(1.0 - t));
        }
        self.leaving.retain(|(_, _, since)| time - since < LEAVE);

        let shown_blocks = &shown.order[..shown.order.len().min(MOST)];
        let mut moving = !self.leaving.is_empty();
        let mut hovered = None;
        let pointer = response.hover_pos();
        for &i in shown_blocks {
            let item = &shown.items[i];
            let Some(block) = self.placed.get(&item.path) else { continue };
            moving |= time - block.since < MOVE;
            let rect = block.at(time).shrink(GAP / 2.0);
            if pointer.is_some_and(|at| block.at(time).contains(at)) {
                hovered = Some(i);
            }
            let on = (shown.selected)(item);
            let lit = hovered == Some(i) || shown.hinted == Some(i);
            self.block(ui, &painter, dust, area, item, rect, on, lit, shown);
        }
        if let Some(block) = self.placed.get(&rest_key()) {
            let rect = block.at(time).shrink(GAP / 2.0);
            painter.rect_filled(rect, round(rect), p.panel);
            let label = shown.lang.smaller(shown.order.len() - shown_blocks.len());
            fit(&painter, &label, rect.shrink(8.0), theme::bold(14.0), p.quiet);
        }
        self.specks.fly(&painter);
        if moving {
            ui.ctx().request_repaint();
        }

        if let Some(i) = hovered {
            let item = &shown.items[i];
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            response.clone().on_hover_ui_at_pointer(|ui| {
                ui.set_max_width(380.0);
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(egui::RichText::new(&item.name).font(theme::bold(16.0)));
                ui.label(shown.lang.evidence(item));
                ui.label(egui::RichText::new(item.path.display().to_string()).small().color(p.quiet));
            });
        }
        Touched { hovered, clicked: hovered.filter(|_| response.clicked()) }
    }

    /// Works out new places when what's shown has changed, and starts everything moving there.
    fn arrange(&mut self, shown: &Shown, area: Rect, time: f64, still: bool, dust: Color32) {
        let bytes = shown.order.iter().map(|&i| shown.items[i].size).sum::<u64>();
        let shape = (shown.order.len(), bytes, area);
        // Equal totals can belong to different files after a search or a rescan.
        if self.shape == Some(shape)
            && shown.order.iter().take(MOST).enumerate().all(|(slot, &i)| {
                let item = &shown.items[i];
                self.placed.get(&item.path).is_some_and(|b| b.slot == slot && b.bytes == item.size)
            })
        {
            return;
        }
        let resized = self.shape.is_some_and(|s| s.2 != area);
        self.shape = Some(shape);
        let (blocks, rest) = shown.order.split_at(shown.order.len().min(MOST));
        let mut sizes: Vec<f64> = blocks.iter().map(|&i| shown.items[i].size as f64).collect();
        // The shared block comes last however big it is, so that it stays in its corner.
        let rest: f64 = rest.iter().map(|&i| shown.items[i].size as f64).sum();
        if rest > 0.0 {
            sizes.push(rest.min(sizes.last().copied().unwrap_or(rest) * 4.0));
        }
        let places = layout(&sizes, area);
        let mut placed = HashMap::with_capacity(places.len());
        let keys = blocks.iter().map(|&i| {
            let item = &shown.items[i];
            (item.path.clone(), theme::paint(item.kind).lerp_to_gamma(dust, age(item.idle_days(shown.now)) * 0.8))
        });
        let keys = keys.chain((rest > 0.0).then(|| (rest_key(), Color32::TRANSPARENT)));
        for (slot, ((key, colour), to)) in keys.zip(places).enumerate() {
            let bytes = blocks.get(slot).map_or(0, |&i| shown.items[i].size);
            let from = match self.placed.remove(&key) {
                _ if still || resized => to,
                Some(old) => old.at(time),
                None => Rect::from_center_size(to.center(), to.size() * 0.6),
            };
            placed.insert(key, Block { slot, bytes, from, to, since: time, colour });
        }
        if !still && !resized {
            self.leaving.extend(self.placed.drain().map(|(_, b)| (b.at(time), b.colour, time)));
        }
        self.placed = placed;
    }

    #[allow(clippy::too_many_arguments)]
    fn block(
        &self,
        ui: &Ui,
        painter: &Painter,
        dust: &Dust,
        area: Rect,
        item: &Item,
        rect: Rect,
        on: bool,
        lit: bool,
        shown: &Shown,
    ) {
        if rect.width() < 1.0 || rect.height() < 1.0 {
            return;
        }
        let p = Palette::of(ui.ctx());
        let id = egui::Id::unique(("block", &item.path));
        let days = item.idle_days(shown.now);
        // Picking something wipes it clean.
        let wiped = ui.ctx().animate_bool_with_time(id, on, 0.25);
        let depth = age(days) * (1.0 - wiped);
        let colour = theme::paint(item.kind).lerp_to_gamma(p.dust, depth * 0.21);
        painter.rect_filled(rect, round(rect), colour);
        if rect.width() > 14.0 && rect.height() > 14.0 {
            dust.cover(painter, area, rect.shrink(1.0), depth * 0.54, p.dust);
        }
        if on {
            painter.rect_stroke(rect, round(rect), Stroke::new(2.5, p.ink), StrokeKind::Inside);
        } else if lit {
            painter.rect_stroke(rect, round(rect), Stroke::new(1.5, p.ink), StrokeKind::Inside);
        }

        let wide = rect.width() > 185. && rect.height() > 125.;
        if wide {
            let origin = rect.right_bottom() + vec2(18., 12.);
            let radius = rect.height().min(rect.width()) * 0.68;
            let clip = painter.with_clip_rect(painter.clip_rect().intersect(rect.shrink(3.)));
            for i in 0..5 {
                clip.circle_stroke(
                    origin,
                    radius * (1. - i as f32 * 0.125),
                    Stroke::new(1.3, PRINT.gamma_multiply(0.10)),
                );
            }
        }
        let pad = if wide { vec2(16., 15.) } else { vec2(10., 9.) };
        let inner = rect.shrink2(pad.min(rect.size() * 0.14));
        let big = (rect.width() / 7.5).min(rect.height() / 3.4).clamp(13.0, 40.0);
        let small = (big * 0.55).clamp(13.0, 20.0);
        let mut name = Rect::from_min_max(inner.min, pos2(inner.right() - if on { 26.0 } else { 0.0 }, inner.bottom()));
        if wide {
            let c = inner.min + vec2(14., 14.);
            painter.rect_filled(Rect::from_center_size(c, vec2(28., 28.)), 8, Color32::from_white_alpha(74));
            crate::art::icon(painter, c, item.kind.into(), PRINT, 0.87);
            name.min += vec2(36., (28. - small * 1.2) / 2.);
        }
        if inner.width() > 38.0 && inner.height() > 15.0 {
            fit(painter, &item.name, name, theme::bold(small.min(18.)), PRINT);
        }
        if inner.height() > small + big + 5.0 && inner.width() > 46.0 {
            let size = painter.layout_no_wrap(shown.lang.size(item.size), theme::bold(big), PRINT);
            if size.size().x <= inner.width() {
                let at = Align2::LEFT_BOTTOM.anchor_size(inner.left_bottom() + vec2(0.0, big * 0.12), size.size());
                painter.galley(at.min, size, PRINT);
                let ago = painter.layout_no_wrap(shown.lang.ago(days), theme::text(small.min(16.0)), PRINT);
                let ago_at = at.left_top() - vec2(0.0, ago.size().y - big * 0.08);
                if ago.size().x <= inner.width()
                    && ago_at.y > inner.top() + (small * 1.3).max(if wide { 31. } else { 0. })
                {
                    painter.galley(ago_at, ago, PRINT);
                }
            }
        }
        if wiped > 0.0 && rect.width() > 30.0 && rect.height() > 30.0 {
            let centre = pos2(rect.right() - 18.0, rect.top() + if wide { 29. } else { 18. });
            badge(painter, centre, 10.0 * arrive(wiped));
        }
    }
}

fn rest_key() -> PathBuf {
    PathBuf::from("\0rest")
}

fn round(rect: Rect) -> CornerRadius {
    CornerRadius::same((rect.width().min(rect.height()) / 5.0).clamp(1.0, 12.0) as u8)
}

fn badge(painter: &Painter, c: Pos2, r: f32) {
    painter.circle_filled(c, r, PRINT);
    let s = r / 10.0;
    let points = vec![c + vec2(-4.2, 0.4) * s, c + vec2(-1.2, 3.4) * s, c + vec2(4.4, -3.2) * s];
    painter.line(points, Stroke::new(2.2 * s, Color32::WHITE));
}

/// Writes text from the top left, cut to the width there is.
pub fn fit(painter: &Painter, text: &str, rect: Rect, font: FontId, colour: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = painter.layout_job(job);
    painter.galley(rect.min, galley, colour);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_total_different_results_replace_the_map() {
        let mut items = crate::demo::items();
        items[1].size = items[0].size;
        let mut map = Blocks::default();
        for index in [0, 1] {
            let shown =
                Shown { items: &items, order: &[index], selected: &|_| false, hinted: None, now: 0, lang: Lang::En };
            map.arrange(&shown, area(), 0., true, Color32::WHITE);
            assert!(map.place_of(&items[index].path).is_some());
            assert!(map.place_of(&items[1 - index].path).is_none());
        }
    }

    fn area() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 420.0))
    }

    #[test]
    fn blocks_fill_the_space_in_proportion() {
        let sizes = [90.0, 40.0, 40.0, 22.0, 9.0, 5.0, 5.0, 1.0, 0.4];
        let rects = layout(&sizes, area());
        assert_eq!(rects.len(), sizes.len());
        let total: f64 = sizes.iter().sum();
        for (r, s) in rects.iter().zip(sizes) {
            let expected = s / total * area().area() as f64;
            assert!((r.area() as f64 - expected).abs() < expected * 0.02 + 1.0, "{r:?} for {s}");
            assert!(area().expand(0.1).contains_rect(*r));
        }
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let shared = a.intersect(*b);
                assert!(shared.width() <= 0.1 || shared.height() <= 0.1, "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn shapes_stay_readable() {
        let sizes: Vec<f64> = (1..=40).rev().map(f64::from).collect();
        let bad = layout(&sizes, area())
            .iter()
            .filter(|r| (r.width() / r.height()).max(r.height() / r.width()) > 3.5)
            .count();
        assert!(bad <= 2, "{bad} long thin blocks");
    }

    #[test]
    fn odd_input() {
        assert!(layout(&[], area()).is_empty());
        assert_eq!(layout(&[5.0], area()), [area()]);
        assert_eq!(layout(&[0.0, 0.0], area()).len(), 2);
        assert_eq!(layout(&[1.0], Rect::from_min_size(pos2(0.0, 0.0), Vec2::ZERO)).len(), 1);
    }
}
