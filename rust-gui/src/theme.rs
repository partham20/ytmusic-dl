//! Look and feel: a Windows 11 style dark/light palette, fonts and small widgets.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Response,
    Sense, Stroke, Theme, Ui, Vec2,
};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub layer: Color32,
    pub layer_strong: Color32,
    pub hover: Color32,
    pub stroke: Color32,
    pub stroke_strong: Color32,
    pub ink: Color32,
    pub ink2: Color32,
    pub ink3: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub violet: Color32,
    pub pink: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const DARK: Palette = Palette {
    bg: hex(0x202020),
    layer: hex(0x272727),
    layer_strong: hex(0x2d2d2d),
    hover: hex(0x323232),
    stroke: hex(0x333333),
    stroke_strong: hex(0x3e3e3e),
    ink: hex(0xf1f2f6),
    ink2: hex(0xa9adbb),
    ink3: hex(0x6f7384),
    accent: hex(0x4cc2ff),
    on_accent: hex(0x00213b),
    ok: hex(0x4fd18b),
    warn: hex(0xf4b446),
    danger: hex(0xff6a5c),
    violet: hex(0x9b8cff),
    pink: hex(0xff7aa8),
};

pub const LIGHT: Palette = Palette {
    bg: hex(0xf3f3f3),
    layer: hex(0xfafafa),
    layer_strong: hex(0xffffff),
    hover: hex(0xeaeaea),
    stroke: hex(0xe2e2e2),
    stroke_strong: hex(0xd2d2d2),
    ink: hex(0x1b1c22),
    ink2: hex(0x5b5f6d),
    ink3: hex(0x8e92a0),
    accent: hex(0x0067c0),
    on_accent: hex(0xffffff),
    ok: hex(0x1f9d55),
    warn: hex(0xc27a00),
    danger: hex(0xc42b1c),
    violet: hex(0x6a52ec),
    pink: hex(0xd6336c),
};

pub fn palette(ui: &Ui) -> Palette {
    if ui.visuals().dark_mode {
        DARK
    } else {
        LIGHT
    }
}

pub const SEMIBOLD: &str = "semibold";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Segoe UI on Windows (falls back to egui's own fonts elsewhere), plus a semibold family.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut regular: Option<String> = None;
    let mut bold: Option<String> = None;
    let candidates: &[(&str, &str)] = if cfg!(windows) {
        &[(
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\seguisb.ttf",
        )]
    } else {
        &[
            (
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
            ),
            (
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
            ),
            (
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            ),
        ]
    };
    for (r, b) in candidates {
        if let Ok(bytes) = std::fs::read(r) {
            fonts
                .font_data
                .insert("ui".into(), FontData::from_owned(bytes).into());
            regular = Some("ui".into());
            if let Ok(bytes) = std::fs::read(b) {
                fonts
                    .font_data
                    .insert("ui-bold".into(), FontData::from_owned(bytes).into());
                bold = Some("ui-bold".into());
            }
            break;
        }
    }
    let base = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut prop = base.clone();
    if let Some(r) = &regular {
        prop.insert(0, r.clone());
    }
    let mut semi = base;
    if let Some(b) = bold.as_ref().or(regular.as_ref()) {
        semi.insert(0, b.clone());
    }
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semi);
    ctx.set_fonts(fonts);
}

fn visuals(p: Palette, dark: bool) -> egui::Visuals {
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let r = CornerRadius::same(6);
    v.panel_fill = p.bg;
    v.window_fill = p.layer_strong;
    v.window_stroke = Stroke::new(1.0_f32, p.stroke_strong);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = if dark { hex(0x1b1b1b) } else { hex(0xffffff) };
    v.faint_bg_color = p.layer;
    v.code_bg_color = p.layer_strong;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.override_text_color = None;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.layer;
    w.noninteractive.weak_bg_fill = p.layer;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.stroke);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.ink2);
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = p.layer_strong;
    w.inactive.weak_bg_fill = p.layer_strong;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.stroke);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.ink);
    w.inactive.corner_radius = r;

    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.stroke_strong);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, p.ink);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.layer;
    w.active.weak_bg_fill = p.layer;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, p.ink);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open.bg_fill = p.layer_strong;
    w.open.weak_bg_fill = p.layer_strong;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.stroke_strong);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.ink);
    w.open.corner_radius = r;
    v
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_visuals_of(Theme::Dark, visuals(DARK, true));
    ctx.set_visuals_of(Theme::Light, visuals(LIGHT, false));
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.combo_width = 140.0;
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.floating = true;
        use egui::TextStyle::*;
        s.text_styles.insert(Body, FontId::proportional(14.0));
        s.text_styles.insert(Button, FontId::proportional(14.0));
        s.text_styles.insert(Small, FontId::proportional(12.0));
        s.text_styles.insert(Heading, semibold(20.0));
        s.text_styles.insert(Monospace, FontId::monospace(12.5));
    });
}

pub fn set_theme(ctx: &egui::Context, name: &str) {
    ctx.set_theme(match name {
        "dark" => egui::ThemePreference::Dark,
        "light" => egui::ThemePreference::Light,
        _ => egui::ThemePreference::System,
    });
}

/// A rounded "layer" card, like Windows 11 settings cards.
pub fn card(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.layer)
        .stroke(Stroke::new(1.0_f32, p.stroke))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(16, 12))
}

/// Filled accent button (or danger when `danger`).
pub fn primary_button(ui: &mut Ui, text: &str, danger: bool) -> Response {
    let p = palette(ui);
    let (fill, ink) = if danger {
        (
            p.danger,
            if ui.visuals().dark_mode {
                hex(0x2a0400)
            } else {
                Color32::WHITE
            },
        )
    } else {
        (p.accent, p.on_accent)
    };
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(ink).font(semibold(14.0)))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(120.0, 34.0)),
    )
}

/// Windows-style on/off switch.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let p = palette(ui);
    let size = Vec2::new(40.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let enabled = ui.is_enabled();
        let radius = rect.height() / 2.0;
        let painter = ui.painter();
        if *on {
            let fill = if enabled { p.accent } else { p.ink3 };
            painter.rect_filled(rect, radius, fill);
        } else {
            painter.rect_filled(rect, radius, Color32::TRANSPARENT);
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0_f32, if resp.hovered() { p.ink } else { p.ink2 }),
                egui::StrokeKind::Inside,
            );
        }
        let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
        let knob = if *on { p.on_accent } else { p.ink2 };
        let r = if resp.hovered() { 6.5 } else { 6.0 };
        painter.circle_filled(egui::pos2(x, rect.center().y), r, knob);
    }
    resp
}

/// Segmented control (like the Theme picker in Windows settings). Returns true on change.
pub fn segmented(ui: &mut Ui, value: &mut String, options: &[(&str, &str)]) -> bool {
    let p = palette(ui);
    let mut changed = false;
    egui::Frame::new()
        .fill(p.layer_strong)
        .stroke(Stroke::new(1.0_f32, p.stroke))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // always left to right, even inside a right-aligned row
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                for (key, label) in options {
                    let on = value == key;
                    let text = egui::RichText::new(*label).color(if on { p.ink } else { p.ink2 });
                    let b = egui::Button::new(if on { text.font(semibold(13.5)) } else { text })
                        .fill(if on { p.hover } else { Color32::TRANSPARENT })
                        .stroke(if on {
                            Stroke::new(1.0_f32, p.stroke_strong)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(0.0, 26.0));
                    if ui.add(b).clicked() && !on {
                        *value = key.to_string();
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Small rounded label with a tinted background.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.16))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(12.0).color(color));
        })
        .response
}
