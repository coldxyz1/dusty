//! Small controls the views share.

use crate::art::{Icon, icon};
use crate::blocks::arrive;
use crate::theme::{self, Palette};
use eframe::egui::{
    self, Align2, CornerRadius, Key, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo, epaint::StrokeKind, pos2,
    vec2,
};

/// A slider that stops only at the given number of places. Returns the new place.
pub fn stops(ui: &mut Ui, label: &str, value: &str, at: usize, count: usize, width: f32) -> usize {
    let p = Palette::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(width, 52.0), Sense::hover());
    ui.painter().text(rect.left_top(), Align2::LEFT_TOP, label, theme::text(15.0), p.quiet);
    ui.painter().text(rect.right_top(), Align2::RIGHT_TOP, value, theme::bold(16.0), p.glow);

    let track = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 24.0), rect.max);
    let r = ui.interact(track, ui.scope_id().with(label), Sense::click_and_drag());
    let (from, to) = (track.left() + 11.0, track.right() - 11.0);
    let x = |n: f32| from + (to - from) * n / (count - 1) as f32;
    let mut new = at;
    if let Some(pointer) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
        new = (((pointer.x - from) / (to - from)).clamp(0.0, 1.0) * (count - 1) as f32).round() as usize;
    }
    if r.has_focus() {
        ui.memory_mut(|m| {
            let keep = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
            m.set_focus_lock_filter(r.id, keep);
        });
        let step = ui.input(|i| i.num_presses(Key::ArrowRight) as i64 - i.num_presses(Key::ArrowLeft) as i64);
        new = (new as i64 + step).clamp(0, count as i64 - 1) as usize;
    }
    let shown = ui.ctx().animate_value_with_time(r.id.with("at"), new as f32, 0.12);
    let y = track.center().y;
    let bar = |a: f32, b: f32| Rect::from_min_max(pos2(a, y - 2.5), pos2(b, y + 2.5));
    ui.painter().rect_filled(bar(from - 4.0, to + 4.0), CornerRadius::same(4), p.well);
    ui.painter().rect_filled(bar(from - 4.0, x(shown)), CornerRadius::same(4), p.lamp);
    let grown = ui.ctx().animate_bool_with_time(r.id.with("grown"), r.hovered() || r.dragged(), 0.083);
    ui.painter().circle(pos2(x(shown), y), 7.5 + 2.0 * grown, p.panel, Stroke::new(3.0, p.lamp));
    if r.has_focus() {
        ui.painter().circle_stroke(pos2(x(shown), y), 14.0, Stroke::new(2.0, p.lamp));
    }
    r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, format!("{label} {value}")));
    r.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    new
}

/// Two or more views, with a marker that slides to the open one.
pub fn tabs(ui: &mut Ui, labels: &[&str], open: usize) -> usize {
    let p = Palette::of(ui.ctx());
    let galleys: Vec<_> =
        labels.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), theme::bold(15.5), p.ink)).collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 52.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 8.0, 40.0), Sense::hover());

    let id = ui.scope_id().with("tabs");
    let start = |n: usize| rect.left() + 4.0 + widths[..n].iter().sum::<f32>();
    let left = ui.ctx().animate_value_with_time(id.with("x"), start(open), 0.167);
    let width = ui.ctx().animate_value_with_time(id.with("w"), widths[open], 0.167);
    let marker = Rect::from_min_size(pos2(left, rect.top() + 4.0), vec2(width, rect.height() - 8.0));
    ui.painter().rect_filled(marker, CornerRadius::same(9), p.glow.gamma_multiply(0.13));
    let mut picked = open;
    for (n, galley) in galleys.into_iter().enumerate() {
        let cell = Rect::from_min_size(pos2(start(n), rect.top()), vec2(widths[n], rect.height()));
        let r = ui.interact(cell, id.with(n), Sense::click());
        let colour = if n == open {
            p.glow
        } else if r.hovered() {
            p.ink
        } else {
            p.quiet
        };
        icon(
            ui.painter(),
            cell.left_center() + vec2(23., 0.),
            if n == 0 { Icon::Map } else { Icon::Spark },
            colour,
            0.84,
        );
        ui.painter().galley_with_override_text_color(
            cell.center() + vec2(12., 0.) - galley.size() / 2.0,
            galley,
            colour,
        );
        focus_ring(ui, &r, cell.shrink(3.0));
        r.widget_info(|| WidgetInfo::selected(Role::Tab, true, n == open, labels[n]));
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            picked = n;
        }
    }
    picked
}

/// Shows how full a drive is. The bar runs to its new length when that changes.
pub fn gauge(ui: &Ui, id: egui::Id, rect: Rect, used: f32) {
    let p = Palette::of(ui.ctx());
    let round = CornerRadius::same((rect.height() / 2.0).min(8.0) as u8);
    ui.painter().rect_filled(rect, round, p.well);
    let used = ui.ctx().animate_value_with_time(id, used.clamp(0.0, 1.0), 0.6);
    let mut fill = rect;
    fill.set_width((rect.width() * used).max(rect.height()));
    ui.painter().rect_filled(
        fill,
        round,
        if used > 0.9 { p.danger } else { theme::paint(crate::model::Kind::Archive) },
    );
}

pub fn tick(ui: &Ui, id: egui::Id, cell: Rect, on: bool, hovered: bool) {
    let p = Palette::of(ui.ctx());
    let t = ui.ctx().animate_bool_with_time(id.with("tick"), on, 0.12);
    let rect = Rect::from_center_size(cell.center(), vec2(18.0, 18.0));
    let round = CornerRadius::same(5);
    ui.painter().rect_stroke(
        rect,
        round,
        Stroke::new(1.4, if hovered { p.ink } else { p.quiet.gamma_multiply(0.65) }),
        StrokeKind::Inside,
    );
    if t > 0.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * (0.5 + 0.5 * arrive(t)));
        ui.painter().rect_filled(grown, round, p.lamp.gamma_multiply(t));
        let c = rect.center();
        ui.painter()
            .line(vec![c + vec2(-4.8, 0.4), c + vec2(-1.3, 4.0), c + vec2(5.0, -3.6)], Stroke::new(2.4 * t, p.on_lamp));
    }
}

pub fn focus_ring(ui: &Ui, r: &Response, rect: Rect) {
    if r.has_focus() {
        let p = Palette::of(ui.ctx());
        ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(2.0, p.ink), StrokeKind::Inside);
    }
}

pub fn folder_icon(ui: &Ui, c: egui::Pos2, colour: egui::Color32) {
    let pts = [(-8.0, 6.0), (-8.0, -6.0), (-2.5, -6.0), (-0.5, -3.5), (8.0, -3.5), (8.0, 6.0), (-8.0, 6.0)];
    ui.painter().line(pts.iter().map(|(x, y)| c + vec2(*x, *y)).collect(), Stroke::new(1.6, colour));
}

/// A filter that is on or off, with the colour its blocks have.
pub fn chip(ui: &mut Ui, label: &str, count: usize, colour: egui::Color32, on: bool) -> bool {
    let p = Palette::of(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.into(), theme::text(14.), p.ink);
    let num = ui.painter().layout_no_wrap(count.to_string(), theme::bold(13.), p.quiet);
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + num.size().x + 35., 32.), Sense::click());
    let active = ui.ctx().animate_bool_with_time(r.id.with("active"), on || r.hovered(), 0.12);
    ui.painter().rect_filled(rect, 9, p.panel.lerp_to_gamma(colour, active * 0.16));
    let edge = if on { p.glow } else { p.line };
    ui.painter().rect_stroke(rect, 9, Stroke::new(1., edge), StrokeKind::Inside);
    ui.painter().circle_filled(rect.left_center() + vec2(12., 0.), 4., colour);
    ui.painter().galley(rect.left_center() + vec2(21., -galley.size().y / 2.), galley, p.ink);
    ui.painter().galley(rect.right_center() - vec2(8. + num.size().x, num.size().y / 2.), num, p.quiet);
    focus_ring(ui, &r, rect);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{label} {count}")));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn tool(ui: &mut Ui, kind: Icon, label: &str, show_label: bool) -> bool {
    let p = Palette::of(ui.ctx());
    let text = ui.painter().layout_no_wrap(label.to_string(), theme::text(14.5), p.ink);
    let width = if show_label { 44. + text.size().x } else { 35. };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
    ui.painter().rect_filled(rect, 9, if r.hovered() { p.well } else { p.panel });
    ui.painter().rect_stroke(rect, 9, Stroke::new(1., p.line), StrokeKind::Inside);
    icon(ui.painter(), rect.left_center() + vec2(17., 0.), kind, p.ink, 0.92);
    if show_label {
        ui.painter().galley(rect.left_center() + vec2(32., -text.size().y / 2.), text, p.ink);
    }
    focus_ring(ui, &r, rect);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    r.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
