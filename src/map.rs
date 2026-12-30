//! The map: size going up, time since last use going right. The marked corner is the filter,
//! and dragging its edges changes it.

use crate::i18n::Lang;
use crate::model::{GB, Item, MB, MIN_SIZE};
use crate::theme::{self, Palette};
use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, epaint::StrokeKind, pos2, vec2,
};

pub const SIZES: [u64; 10] = [MIN_SIZE, 250 * MB, 500 * MB, GB, 2 * GB, 5 * GB, 10 * GB, 20 * GB, 50 * GB, 100 * GB];
pub const SPANS: [u32; 7] = [0, 30, 90, 180, 365, 730, 1095];
const OLDEST: f32 = 1825.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Limits {
    pub size: u64,
    pub days: u32,
}

impl Limits {
    pub fn admits(&self, item: &Item, now: i64) -> bool {
        item.size >= self.size && item.idle_days(now) >= self.days as f32
    }
}

/// 0 at "today", 1 at five years. Recent months get more room than distant ones.
pub fn age_fraction(days: f32) -> f32 {
    ((1.0 + days.clamp(0.0, OLDEST) / 45.0).ln() / (1.0 + OLDEST / 45.0).ln()).clamp(0.0, 1.0)
}

struct Scale {
    plot: Rect,
    top: f32,
}

impl Scale {
    fn x(&self, days: f32) -> f32 {
        self.plot.left() + age_fraction(days) * self.plot.width()
    }

    fn y(&self, size: u64) -> f32 {
        let low = (MIN_SIZE as f32).ln();
        let t = ((size as f32).max(MIN_SIZE as f32).ln() - low) / (self.top - low);
        self.plot.bottom() - t.min(1.0) * self.plot.height()
    }

    fn nearest_span(&self, x: f32) -> u32 {
        nearest(SPANS, |d| (self.x(d as f32) - x).abs())
    }

    fn nearest_size(&self, y: f32) -> u64 {
        nearest(SIZES, |s| (self.y(s) - y).abs())
    }
}

fn nearest<T: Copy>(options: impl IntoIterator<Item = T>, distance: impl Fn(T) -> f32) -> T {
    options.into_iter().min_by(|a, b| distance(*a).total_cmp(&distance(*b))).expect("options are never empty")
}

/// Draws the map. Returns the index of an item that was clicked.
pub fn show(
    ui: &mut Ui,
    items: &[Item],
    shown: impl Fn(&Item) -> bool,
    selected: impl Fn(&Item) -> bool,
    limits: &mut Limits,
    now: i64,
    lang: Lang,
) -> Option<usize> {
    let p = Palette::of(ui.ctx());
    let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, CornerRadius::same(6), p.sheet);

    let plot = Rect::from_min_max(area.min + vec2(68.0, 18.0), area.max - vec2(26.0, 34.0));
    let largest = items.iter().map(|i| i.size).max().unwrap_or(0).max(120 * GB);
    let scale = Scale { plot, top: (largest as f32 * 2.0).ln() };

    for size in [MIN_SIZE, GB, 10 * GB, 100 * GB, 1024 * GB] {
        if size <= largest {
            let y = scale.y(size);
            painter.hline(plot.x_range(), y, Stroke::new(1.0, p.line.gamma_multiply(0.6)));
            painter.text(
                pos2(plot.left() - 10.0, y),
                Align2::RIGHT_CENTER,
                lang.size(size),
                theme::text(13.0),
                p.quiet,
            );
        }
    }
    let ticks = [
        (0.0, lang.t("Used today", "Ma használva")),
        (30.0, lang.t("1 month ago", "1 hónapja")),
        (90.0, lang.t("3 months", "3 hónapja")),
        (180.0, lang.t("6 months", "6 hónapja")),
        (365.0, lang.t("1 year", "1 éve")),
        (730.0, lang.t("2 years", "2 éve")),
        (OLDEST, lang.t("5 years or more", "5 éve vagy régebben")),
    ];
    let mut label_end = f32::MIN;
    for (i, (days, label)) in ticks.iter().enumerate() {
        let x = scale.x(*days);
        painter.vline(x, plot.y_range(), Stroke::new(1.0, p.line.gamma_multiply(0.35)));
        let anchor = match i {
            0 => Align2::LEFT_TOP,
            i if i == ticks.len() - 1 => Align2::RIGHT_TOP,
            _ => Align2::CENTER_TOP,
        };
        let galley = painter.layout_no_wrap((*label).into(), theme::text(13.0), p.quiet);
        let rect = anchor.anchor_size(pos2(x, plot.bottom() + 9.0), galley.size());
        if rect.left() > label_end + 8.0 {
            label_end = rect.right();
            painter.galley(rect.min, galley, p.quiet);
        }
    }

    // The marked corner, and its three handles.
    let corner = pos2(scale.x(limits.days as f32), scale.y(limits.size));
    let region = Rect::from_min_max(pos2(corner.x, plot.top() - 10.0), pos2(plot.right() + 14.0, corner.y));
    painter.rect_filled(region, CornerRadius::same(3), p.forgotten.gamma_multiply(0.09));

    let id = ui.scope_id().with("map");
    let grip = |ui: &Ui, name: &str, rect: Rect, cursor: CursorIcon| {
        let r = ui.interact(rect, id.with(name), Sense::drag());
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        r
    };
    let side = grip(
        ui,
        "side",
        Rect::from_x_y_ranges(corner.x - 6.0..=corner.x + 6.0, region.top()..=corner.y),
        CursorIcon::ResizeHorizontal,
    );
    let base = grip(
        ui,
        "base",
        Rect::from_x_y_ranges(corner.x..=region.right(), corner.y - 6.0..=corner.y + 6.0),
        CursorIcon::ResizeVertical,
    );
    let both = grip(ui, "both", Rect::from_center_size(corner, vec2(34.0, 34.0)), CursorIcon::ResizeNeSw);
    for (r, moves_x, moves_y) in [(&side, true, false), (&base, false, true), (&both, true, true)] {
        if let (true, Some(at)) = (r.dragged(), r.interact_pointer_pos()) {
            if moves_x {
                limits.days = scale.nearest_span(at.x);
            }
            if moves_y {
                limits.size = scale.nearest_size(at.y);
            }
        }
    }
    let live = [&side, &base, &both].iter().any(|r| r.hovered() || r.dragged());

    // Big things first, so small ones stay on top and can be reached.
    let mut order: Vec<usize> = (0..items.len()).filter(|&i| shown(&items[i])).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(items[i].size));
    let place = |item: &Item| {
        let center = pos2(scale.x(item.idle_days(now)), scale.y(item.size));
        let radius = (item.size as f32 / GB as f32).sqrt() * 2.2 + 3.0;
        (center, radius.min(24.0))
    };
    let pointer = response.hover_pos();
    let hit = pointer.and_then(|at| {
        order.iter().rev().copied().find(|&i| {
            let (c, r) = place(&items[i]);
            c.distance(at) <= r.max(6.0)
        })
    });
    let mut taken: Vec<Rect> = vec![Rect::from_center_size(corner, vec2(26.0, 26.0))];
    for &i in &order {
        let item = &items[i];
        let (center, radius) = place(item);
        let inside = limits.admits(item, now);
        let colour = p.age(age_fraction(item.idle_days(now)));
        painter.circle_filled(center, radius, colour.gamma_multiply(if inside { 0.88 } else { 0.35 }));
        painter.circle_stroke(center, radius, Stroke::new(1.0, p.sheet));
        if selected(item) {
            painter.circle_stroke(center, radius + 3.0, Stroke::new(2.5, p.action));
        }
        if hit == Some(i) {
            painter.circle_stroke(center, radius + 1.5, Stroke::new(1.5, p.ink));
        }
    }
    let dots: Vec<(Pos2, f32)> = order.iter().map(|&i| place(&items[i])).collect();
    for (n, &i) in order.iter().enumerate().filter(|(_, i)| limits.admits(&items[**i], now)).take(12) {
        let (center, radius) = dots[n];
        let galley = painter.layout_no_wrap(shorten(&items[i].name, 26), theme::semi(13.0), p.ink);
        let gap = radius + 6.0;
        let sides = [
            (Align2::LEFT_CENTER, vec2(gap, 0.0)),
            (Align2::RIGHT_CENTER, vec2(-gap, 0.0)),
            (Align2::CENTER_TOP, vec2(0.0, radius + 2.0)),
            (Align2::CENTER_BOTTOM, vec2(0.0, -radius - 2.0)),
        ];
        let fits = sides.into_iter().find_map(|(anchor, offset)| {
            let rect = anchor.anchor_size(center + offset, galley.size());
            let clear = region.shrink(3.0).contains_rect(rect)
                && !taken.iter().any(|t| t.intersects(rect))
                && !dots.iter().enumerate().any(|(m, (c, r))| m != n && rect.distance_to_pos(*c) < *r);
            clear.then_some(rect)
        });
        if let Some(rect) = fits {
            taken.push(rect.expand(2.0));
            painter.galley(rect.min, galley, p.ink);
        }
    }

    let edge = Stroke::new(if live { 2.5 } else { 1.5 }, p.forgotten);
    painter.vline(corner.x, region.top()..=corner.y, edge);
    painter.hline(corner.x..=region.right(), corner.y, edge);
    let knob = Rect::from_center_size(corner, vec2(16.0, 16.0));
    painter.rect(knob, CornerRadius::same(4), p.forgotten, Stroke::new(2.0, p.sheet), StrokeKind::Outside);
    for d in [-2.5, 2.5] {
        painter.line_segment(
            [corner + vec2(d - 2.5, d + 2.5), corner + vec2(d + 2.5, d - 2.5)],
            Stroke::new(1.5, p.on_action),
        );
    }

    if let Some(i) = hit {
        let item = &items[i];
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        response.clone().on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(360.0);
            ui.label(egui::RichText::new(&item.name).font(theme::semi(16.0)));
            ui.label(format!("{}, {}", lang.size(item.size), lower_first(&lang.ago(item.idle_days(now)))));
            ui.label(egui::RichText::new(item.path.display().to_string()).small().color(p.quiet));
        });
    }
    if response.clicked() { hit } else { None }
}

pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max - 1).collect::<String>().trim_end().to_string() + "…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_snap_back_to_every_choice() {
        let scale =
            Scale { plot: Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 260.0)), top: (150.0 * GB as f32).ln() };
        for d in SPANS {
            assert_eq!(scale.nearest_span(scale.x(d as f32)), d);
        }
        for s in SIZES {
            assert_eq!(scale.nearest_size(scale.y(s)), s);
        }
    }

    #[test]
    fn older_is_further_right() {
        let xs: Vec<f32> = [0.0, 1.0, 30.0, 400.0, 1800.0].into_iter().map(age_fraction).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(age_fraction(99_999.0), 1.0);
    }
}
