//! Thème visuel : bleu nuit (inspiré de JCF Portable), accent bleu vif et orange ; polices Inter et JetBrains Mono.
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::sync::Arc;

use std::sync::atomic::{AtomicBool, Ordering};

/// Mode nuit : palette rouge sombre qui préserve la vision nocturne
static NIGHT: AtomicBool = AtomicBool::new(false);

pub fn night() -> bool {
    NIGHT.load(Ordering::Relaxed)
}

/// En mode nuit, ramène une couleur quelconque vers le rouge (même luminosité)
pub fn tint(c: Color32) -> Color32 {
    if !night() {
        return c;
    }
    let l = 0.3 * c.r() as f32 + 0.59 * c.g() as f32 + 0.11 * c.b() as f32;
    Color32::from_rgba_unmultiplied(l.min(255.0) as u8, (l * 0.3) as u8, (l * 0.22) as u8, c.a())
}

pub fn set_night(on: bool) {
    NIGHT.store(on, Ordering::Relaxed);
}

#[allow(non_snake_case)]
#[inline]
pub fn BG() -> Color32 {
    if night() {
        Color32::from_rgb(8, 2, 2)
    } else {
        Color32::from_rgb(5, 19, 42)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn PANEL() -> Color32 {
    if night() {
        Color32::from_rgb(14, 4, 4)
    } else {
        Color32::from_rgb(7, 26, 53)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn CARD() -> Color32 {
    if night() {
        Color32::from_rgb(24, 6, 6)
    } else {
        Color32::from_rgb(11, 40, 78)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn BORDER() -> Color32 {
    if night() {
        Color32::from_rgb(110, 20, 16)
    } else {
        Color32::from_rgb(31, 111, 194)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn TEXT() -> Color32 {
    if night() {
        Color32::from_rgb(230, 70, 55)
    } else {
        Color32::from_rgb(234, 244, 255)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn MUTED() -> Color32 {
    if night() {
        Color32::from_rgb(150, 50, 40)
    } else {
        Color32::from_rgb(160, 190, 225)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn ACCENT() -> Color32 {
    if night() {
        Color32::from_rgb(200, 45, 30)
    } else {
        Color32::from_rgb(29, 140, 240)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn CYAN() -> Color32 {
    if night() {
        Color32::from_rgb(240, 110, 80)
    } else {
        Color32::from_rgb(80, 220, 255)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn GREEN() -> Color32 {
    if night() {
        Color32::from_rgb(200, 120, 40)
    } else {
        Color32::from_rgb(63, 185, 80)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn AMBER() -> Color32 {
    if night() {
        Color32::from_rgb(220, 120, 40)
    } else {
        Color32::from_rgb(240, 175, 40)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn ORANGE() -> Color32 {
    if night() {
        Color32::from_rgb(235, 90, 40)
    } else {
        Color32::from_rgb(242, 140, 15)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn RED() -> Color32 {
    if night() {
        Color32::from_rgb(255, 40, 30)
    } else {
        Color32::from_rgb(248, 81, 73)
    }
}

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
    apply_visuals(ctx);
}

/// Couleurs de l'interface (jour ou nuit) ; rappelée quand on bascule le mode nuit
pub fn apply_visuals(ctx: &egui::Context) {
    let p = |d: (u8, u8, u8), n: (u8, u8, u8)| {
        let c = if night() { n } else { d };
        Color32::from_rgb(c.0, c.1, c.2)
    };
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
        v.override_text_color = Some(TEXT());
        v.panel_fill = PANEL();
        v.window_fill = CARD();
        v.extreme_bg_color = BG();
        v.faint_bg_color = p((9, 33, 66), (18, 5, 5));
        v.window_stroke = Stroke::new(1.0_f32, BORDER());
        v.window_corner_radius = egui::CornerRadius::same(10);
        v.menu_corner_radius = egui::CornerRadius::same(8);
        v.selection.bg_fill = if night() { Color32::from_rgba_unmultiplied(160, 30, 20, 120) } else { Color32::from_rgba_unmultiplied(29, 140, 240, 110) };
        v.selection.stroke = Stroke::new(1.0_f32, if night() { TEXT() } else { Color32::WHITE });
        v.hyperlink_color = ACCENT();
        let r = egui::CornerRadius::same(6);
        v.widgets.noninteractive.bg_fill = PANEL();
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p((20, 66, 118), (60, 14, 10)));
        v.widgets.noninteractive.corner_radius = r;
        v.widgets.inactive.bg_fill = p((14, 52, 98), (40, 10, 8));
        v.widgets.inactive.weak_bg_fill = p((14, 52, 98), (40, 10, 8));
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p((26, 79, 134), (80, 18, 14)));
        v.widgets.inactive.corner_radius = r;
        v.widgets.hovered.bg_fill = p((22, 79, 140), (70, 16, 12));
        v.widgets.hovered.weak_bg_fill = p((22, 79, 140), (70, 16, 12));
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT());
        v.widgets.hovered.corner_radius = r;
        v.widgets.active.bg_fill = p((29, 111, 196), (110, 24, 18));
        v.widgets.active.weak_bg_fill = p((29, 111, 196), (110, 24, 18));
        v.widgets.active.corner_radius = r;
        v.widgets.open.corner_radius = r;
        if night() {
            let t = Stroke::new(1.0_f32, TEXT());
            v.widgets.noninteractive.fg_stroke = t;
            v.widgets.inactive.fg_stroke = t;
            v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::from_rgb(255, 110, 90));
            v.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::from_rgb(255, 110, 90));
            v.widgets.open.fg_stroke = t;
        }
    });
}

/// Cadre "carte" arrondi
pub fn card() -> egui::Frame {
    egui::Frame::default()
        .fill(CARD())
        .stroke(Stroke::new(1.0_f32, BORDER()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(10))
}

pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(crate::i18n::tr(text.to_string()))
            .strong()
            .color(if night() { Color32::from_rgb(20, 4, 4) } else { Color32::WHITE }),
    )
    .fill(ORANGE())
}

pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(crate::i18n::tr(text).to_uppercase())
            .small()
            .strong()
            .color(MUTED()),
    );
}
