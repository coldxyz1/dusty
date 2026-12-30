//! Colours, type and widget styling.

use crate::model::Kind;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, Theme,
    Visuals, vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    /// The room everything sits in.
    pub room: Color32,
    /// The box the blocks are stacked in.
    pub well: Color32,
    /// Lists, buttons and dialogs.
    pub panel: Color32,
    pub ink: Color32,
    pub quiet: Color32,
    pub line: Color32,
    /// The lamp: the one colour that means "act".
    pub lamp: Color32,
    pub on_lamp: Color32,
    /// Text that has to carry the lamp's meaning on the room itself.
    pub glow: Color32,
    pub danger: Color32,
    pub on_danger: Color32,
    pub dust: Color32,
}

/// Printed on blocks, in both themes.
pub const PRINT: Color32 = Color32::from_rgb(0x10, 0x22, 0x20);

pub const DARK: Palette = Palette {
    room: Color32::from_rgb(0x12, 0x33, 0x30),
    well: Color32::from_rgb(0x0C, 0x26, 0x24),
    panel: Color32::from_rgb(0x1B, 0x44, 0x40),
    ink: Color32::from_rgb(0xF2, 0xF4, 0xE8),
    quiet: Color32::from_rgb(0xA9, 0xC4, 0xBB),
    line: Color32::from_rgb(0x2F, 0x5F, 0x59),
    lamp: Color32::from_rgb(0xFF, 0xCB, 0x3D),
    on_lamp: Color32::from_rgb(0x2B, 0x20, 0x04),
    glow: Color32::from_rgb(0xFF, 0xCB, 0x3D),
    danger: Color32::from_rgb(0xFF, 0x7D, 0x66),
    on_danger: Color32::from_rgb(0x33, 0x0C, 0x05),
    dust: Color32::from_rgb(0xCF, 0xCC, 0xBE),
};

pub const LIGHT: Palette = Palette {
    room: Color32::from_rgb(0xCF, 0xE3, 0xDA),
    well: Color32::from_rgb(0xB4, 0xD0, 0xC5),
    panel: Color32::from_rgb(0xF1, 0xF8, 0xF4),
    ink: Color32::from_rgb(0x10, 0x30, 0x2C),
    quiet: Color32::from_rgb(0x3E, 0x62, 0x5B),
    line: Color32::from_rgb(0x9A, 0xBD, 0xB1),
    lamp: Color32::from_rgb(0xFF, 0xC5, 0x2B),
    on_lamp: Color32::from_rgb(0x2B, 0x20, 0x04),
    glow: Color32::from_rgb(0x10, 0x30, 0x2C),
    danger: Color32::from_rgb(0xC2, 0x3B, 0x22),
    on_danger: Color32::WHITE,
    dust: Color32::from_rgb(0xE6, 0xE4, 0xDA),
};

impl Palette {
    pub fn of(ctx: &egui::Context) -> &'static Palette {
        if ctx.theme() == Theme::Dark { &DARK } else { &LIGHT }
    }
}

/// What a block is made of.
pub fn paint(kind: Kind) -> Color32 {
    match kind {
        Kind::Game => Color32::from_rgb(0xFF, 0x7F, 0x4F),
        Kind::App => Color32::from_rgb(0x55, 0xB7, 0xFF),
        Kind::Video => Color32::from_rgb(0xC3, 0x93, 0xFF),
        Kind::Archive => Color32::from_rgb(0x5C, 0xD6, 0x8D),
        Kind::Other => Color32::from_rgb(0xF5, 0x8F, 0xBE),
    }
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn black(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("black".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes, family) in [
        ("medium", &include_bytes!("../assets/fonts/Gabarito-Medium.ttf")[..], FontFamily::Proportional),
        ("bold", &include_bytes!("../assets/fonts/Gabarito-Bold.ttf")[..], FontFamily::Name("bold".into())),
        ("black", &include_bytes!("../assets/fonts/Gabarito-Black.ttf")[..], FontFamily::Name("black".into())),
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
            (TextStyle::Body, text(15.5)),
            (TextStyle::Button, bold(15.0)),
            (TextStyle::Heading, black(26.0)),
            (TextStyle::Monospace, text(14.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(13.0, 6.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.icon_width = 18.0;
        s.spacing.icon_width_inner = 10.0;
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.interaction.selectable_labels = false;
    });
}

fn visuals(p: &Palette, base: Visuals) -> Visuals {
    let mut v = base;
    v.panel_fill = p.room;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::NONE;
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = Shadow { offset: [0, 18], blur: 50, spread: 0, color: Color32::from_black_alpha(110) };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(70) };
    v.extreme_bg_color = p.well;
    v.faint_bg_color = p.well;
    v.hyperlink_color = p.glow;
    v.weak_text_color = Some(p.quiet);
    v.selection.bg_fill = p.lamp.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.5, p.ink);
    let w = &mut v.widgets;
    for (state, fill, stroke, ink) in [
        (&mut w.noninteractive, p.panel, p.line, p.ink),
        (&mut w.inactive, p.panel, p.panel, p.ink),
        (&mut w.hovered, p.panel, p.lamp, p.ink),
        (&mut w.active, p.line, p.lamp, p.ink),
        (&mut w.open, p.panel, p.lamp, p.ink),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.5, stroke);
        state.fg_stroke = Stroke::new(1.5, ink);
        state.corner_radius = CornerRadius::same(9);
        state.expansion = 0.0;
    }
    v
}

/// The one button in view that does the main thing.
pub fn primary<'a>(p: &Palette, label: impl Into<String>) -> egui::Button<'a> {
    egui::Button::new(egui::RichText::new(label.into()).font(black(17.0)).color(p.on_lamp))
        .fill(p.lamp)
        .stroke(Stroke::NONE)
        .corner_radius(11)
        .min_size(vec2(0.0, 44.0))
}

/// Used only where something is deleted for good.
pub fn destructive<'a>(p: &Palette, label: impl Into<String>) -> egui::Button<'a> {
    egui::Button::new(egui::RichText::new(label.into()).font(bold(16.0)).color(p.on_danger))
        .fill(p.danger)
        .stroke(Stroke::NONE)
        .corner_radius(11)
}

/// A plain button as tall as [`primary`], to stand beside it.
pub fn beside<'a>(label: impl Into<String>) -> egui::Button<'a> {
    egui::Button::new(egui::RichText::new(label.into()).font(bold(16.0))).corner_radius(11).min_size(vec2(0.0, 44.0))
}
