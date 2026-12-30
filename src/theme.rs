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
pub const PRINT: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x2b);

pub const DARK: Palette = Palette {
    room: Color32::from_rgb(0x10, 0x11, 0x16),
    well: Color32::from_rgb(0x1b, 0x1d, 0x25),
    panel: Color32::from_rgb(0x22, 0x25, 0x2e),
    ink: Color32::from_rgb(0xf6, 0xf6, 0xfc),
    quiet: Color32::from_rgb(0xae, 0xb3, 0xc5),
    line: Color32::from_rgb(0x35, 0x38, 0x46),
    lamp: Color32::from_rgb(0xff, 0xa4, 0x78),
    on_lamp: Color32::from_rgb(0x30, 0x19, 0x0e),
    glow: Color32::from_rgb(0xff, 0xa4, 0x78),
    danger: Color32::from_rgb(0xff, 0x79, 0x7d),
    on_danger: Color32::from_rgb(0x30, 0x06, 0x09),
    dust: Color32::from_rgb(0xe3, 0xde, 0xec),
};

pub const LIGHT: Palette = Palette {
    room: Color32::from_rgb(0xf5, 0xf6, 0xfa),
    well: Color32::from_rgb(0xe9, 0xeb, 0xf2),
    panel: Color32::from_rgb(0xff, 0xff, 0xff),
    ink: Color32::from_rgb(0x19, 0x1b, 0x27),
    quiet: Color32::from_rgb(0x56, 0x5e, 0x73),
    line: Color32::from_rgb(0xdb, 0xdf, 0xe9),
    lamp: Color32::from_rgb(0xb9, 0x40, 0x16),
    on_lamp: Color32::from_rgb(0xff, 0xff, 0xff),
    glow: Color32::from_rgb(0xae, 0x36, 0x12),
    danger: Color32::from_rgb(0xc1, 0x2b, 0x3b),
    on_danger: Color32::from_rgb(0xff, 0xff, 0xff),
    dust: Color32::from_rgb(0xec, 0xe7, 0xef),
};

impl Palette {
    pub fn of(ctx: &egui::Context) -> &'static Palette {
        if ctx.theme() == Theme::Dark { &DARK } else { &LIGHT }
    }
}

/// What a block is made of.
pub fn paint(kind: Kind) -> Color32 {
    match kind {
        Kind::Game => Color32::from_rgb(0xff, 0xaa, 0x7f),
        Kind::App => Color32::from_rgb(0x87, 0xc6, 0xff),
        Kind::Video => Color32::from_rgb(0xbc, 0xa6, 0xff),
        Kind::Archive => Color32::from_rgb(0x67, 0xdb, 0xbf),
        Kind::Other => Color32::from_rgb(0xf5, 0x98, 0xbd),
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
        s.spacing.scroll.bar_width = 5.0;
        s.interaction.selectable_labels = false;
    });
}

fn visuals(p: &Palette, base: Visuals) -> Visuals {
    let mut v = base;
    v.panel_fill = p.room;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0, p.line);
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
        (&mut w.inactive, p.panel, p.line, p.ink),
        (&mut w.hovered, p.panel, p.lamp, p.ink),
        (&mut w.active, p.line, p.lamp, p.ink),
        (&mut w.open, p.panel, p.lamp, p.ink),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.5, ink);
        state.corner_radius = CornerRadius::same(9);
        state.expansion = 0.0;
    }
    v
}

/// The one button in view that does the main thing.
pub fn primary<'a>(p: &Palette, label: impl Into<String>) -> egui::Button<'a> {
    egui::Button::new(egui::RichText::new(label.into()).font(bold(16.0)).color(p.on_lamp))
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
