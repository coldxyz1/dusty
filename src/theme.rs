//! Colours, type and widget styling.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, Theme,
    Visuals, epaint, vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    /// Window background.
    pub floor: Color32,
    /// Map, list and dialogs.
    pub sheet: Color32,
    pub ink: Color32,
    pub quiet: Color32,
    pub line: Color32,
    /// Buttons and focus.
    pub action: Color32,
    pub on_action: Color32,
    /// Something used recently…
    pub fresh: Color32,
    /// …fading into something forgotten.
    pub forgotten: Color32,
}

pub const LIGHT: Palette = Palette {
    floor: Color32::from_rgb(0xDF, 0xE5, 0xEE),
    sheet: Color32::from_rgb(0xF9, 0xFB, 0xFE),
    ink: Color32::from_rgb(0x1B, 0x21, 0x42),
    quiet: Color32::from_rgb(0x55, 0x5E, 0x80),
    line: Color32::from_rgb(0xC3, 0xCC, 0xDC),
    action: Color32::from_rgb(0x2A, 0x49, 0xC6),
    on_action: Color32::WHITE,
    fresh: Color32::from_rgb(0x86, 0x9A, 0xC6),
    forgotten: Color32::from_rgb(0xA3, 0x1B, 0x62),
};

pub const DARK: Palette = Palette {
    floor: Color32::from_rgb(0x1A, 0x1F, 0x3A),
    sheet: Color32::from_rgb(0x24, 0x2A, 0x4B),
    ink: Color32::from_rgb(0xE8, 0xEC, 0xF8),
    quiet: Color32::from_rgb(0xA6, 0xAF, 0xCF),
    line: Color32::from_rgb(0x41, 0x49, 0x72),
    action: Color32::from_rgb(0x9D, 0xB2, 0xFF),
    on_action: Color32::from_rgb(0x16, 0x1B, 0x38),
    fresh: Color32::from_rgb(0x6A, 0x7B, 0xB4),
    forgotten: Color32::from_rgb(0xFF, 0x7A, 0xB4),
};

impl Palette {
    pub fn of(ctx: &egui::Context) -> &'static Palette {
        if ctx.theme() == Theme::Dark { &DARK } else { &LIGHT }
    }

    /// `t` runs from 0 (just used) to 1 (forgotten).
    pub fn age(&self, t: f32) -> Color32 {
        self.fresh.lerp_to_gamma(self.forgotten, t.clamp(0.0, 1.0))
    }
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes, family) in [
        ("regular", &include_bytes!("../assets/fonts/FamiljenGrotesk-Regular.ttf")[..], FontFamily::Proportional),
        ("semi", &include_bytes!("../assets/fonts/FamiljenGrotesk-SemiBold.ttf")[..], FontFamily::Name("semi".into())),
        ("bold", &include_bytes!("../assets/fonts/FamiljenGrotesk-Bold.ttf")[..], FontFamily::Name("bold".into())),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        fonts.families.insert(family, std::iter::once(name.to_string()).chain(fallback.clone()).collect());
    }
    ctx.set_fonts(fonts);
    ctx.set_visuals_of(Theme::Light, visuals(&LIGHT, Visuals::light()));
    ctx.set_visuals_of(Theme::Dark, visuals(&DARK, Visuals::dark()));
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, text(13.0)),
            (TextStyle::Body, text(15.0)),
            (TextStyle::Button, semi(15.0)),
            (TextStyle::Heading, bold(24.0)),
            (TextStyle::Monospace, text(14.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.icon_width = 18.0;
        s.spacing.icon_width_inner = 10.0;
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.interaction.selectable_labels = false;
    });
}

fn visuals(p: &Palette, base: Visuals) -> Visuals {
    let mut v = base;
    let round = CornerRadius::same(4);
    v.override_text_color = None;
    v.panel_fill = p.floor;
    v.window_fill = p.sheet;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(4);
    v.window_shadow = Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(60) };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(40) };
    v.extreme_bg_color = p.sheet;
    v.faint_bg_color = p.floor;
    v.hyperlink_color = p.action;
    v.weak_text_color = Some(p.quiet);
    v.selection.bg_fill = p.action.gamma_multiply(0.25);
    v.selection.stroke = Stroke::new(1.5, p.action);
    let w = &mut v.widgets;
    for (state, fill, stroke, ink) in [
        (&mut w.noninteractive, p.sheet, p.line, p.ink),
        (&mut w.inactive, p.sheet, p.line, p.ink),
        (&mut w.hovered, p.sheet, p.action, p.ink),
        (&mut w.active, p.action.gamma_multiply(0.2), p.action, p.ink),
        (&mut w.open, p.sheet, p.action, p.ink),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.5, ink);
        state.corner_radius = round;
        state.expansion = 0.0;
    }
    v
}

pub fn sheet(p: &Palette) -> egui::Frame {
    egui::Frame::new().fill(p.sheet).corner_radius(6)
}

/// The one button in view that does the main thing.
pub fn primary<'a>(p: &Palette, label: impl Into<String>) -> egui::Button<'a> {
    egui::Button::new(egui::RichText::new(label.into()).font(semi(16.0)).color(p.on_action))
        .fill(p.action)
        .stroke(Stroke::NONE)
        .min_size(vec2(0.0, 38.0))
}

/// Used only where something is deleted for good.
pub fn destructive<'a>(p: &Palette, label: impl Into<String>) -> egui::Button<'a> {
    egui::Button::new(egui::RichText::new(label.into()).font(semi(15.0)).color(p.on_action))
        .fill(p.forgotten)
        .stroke(Stroke::NONE)
}

/// How full a drive is.
pub fn gauge(painter: &egui::Painter, rect: egui::Rect, used: f32, p: &Palette, track: Color32) {
    let round = CornerRadius::same((rect.height() / 4.0).min(4.0) as u8);
    painter.rect_filled(rect, round, track);
    let mut fill = rect;
    fill.set_width(rect.width() * used.clamp(0.0, 1.0));
    painter.rect_filled(fill, round, if used > 0.9 { p.forgotten } else { p.fresh });
    painter.rect_stroke(rect, round, Stroke::new(1.0, p.line), epaint::StrokeKind::Inside);
}
