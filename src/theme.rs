//! Thème visuel : bleu nuit (inspiré de JCF Portable), accent bleu vif et orange ; polices Inter et JetBrains Mono.
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(5, 19, 42);
pub const PANEL: Color32 = Color32::from_rgb(7, 26, 53);
pub const CARD: Color32 = Color32::from_rgb(11, 40, 78);
pub const BORDER: Color32 = Color32::from_rgb(31, 111, 194);
pub const TEXT: Color32 = Color32::from_rgb(234, 244, 255);
pub const MUTED: Color32 = Color32::from_rgb(160, 190, 225);
pub const ACCENT: Color32 = Color32::from_rgb(29, 140, 240);
pub const CYAN: Color32 = Color32::from_rgb(80, 220, 255);
pub const GREEN: Color32 = Color32::from_rgb(63, 185, 80);
pub const AMBER: Color32 = Color32::from_rgb(240, 175, 40);
pub const ORANGE: Color32 = Color32::from_rgb(242, 140, 15);
pub const RED: Color32 = Color32::from_rgb(248, 81, 73);

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        Arc::new(FontData::from_static(include_bytes!("../assets/Inter.ttf"))),
    );
    fonts.font_data.insert(
        "jbm".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/JetBrainsMono.ttf"
        ))),
    );
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "inter".into());
    fonts
        .families
        .get_mut(&FontFamily::Monospace)
        .unwrap()
        .insert(0, "jbm".into());
    ctx.set_fonts(fonts);

    ctx.style_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, FontId::proportional(19.0)),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.menu_margin = egui::Margin::same(8);
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.override_text_color = Some(TEXT);
        v.panel_fill = PANEL;
        v.window_fill = CARD;
        v.extreme_bg_color = BG;
        v.faint_bg_color = Color32::from_rgb(9, 33, 66);
        v.window_stroke = Stroke::new(1.0_f32, BORDER);
        v.window_corner_radius = egui::CornerRadius::same(10);
        v.menu_corner_radius = egui::CornerRadius::same(8);
        v.selection.bg_fill = Color32::from_rgba_unmultiplied(29, 140, 240, 110);
        v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        v.hyperlink_color = ACCENT;
        let r = egui::CornerRadius::same(6);
        v.widgets.noninteractive.bg_fill = PANEL;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(20, 66, 118));
        v.widgets.noninteractive.corner_radius = r;
        v.widgets.inactive.bg_fill = Color32::from_rgb(14, 52, 98);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(14, 52, 98);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(26, 79, 134));
        v.widgets.inactive.corner_radius = r;
        v.widgets.hovered.bg_fill = Color32::from_rgb(22, 79, 140);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(22, 79, 140);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        v.widgets.hovered.corner_radius = r;
        v.widgets.active.bg_fill = Color32::from_rgb(29, 111, 196);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(29, 111, 196);
        v.widgets.active.corner_radius = r;
        v.widgets.open.corner_radius = r;
    });
}

/// Cadre "carte" arrondi
pub fn card() -> egui::Frame {
    egui::Frame::default()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(10))
}

pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.to_string())
            .strong()
            .color(Color32::WHITE),
    )
    .fill(ORANGE)
}

pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .small()
            .strong()
            .color(MUTED),
    );
}
