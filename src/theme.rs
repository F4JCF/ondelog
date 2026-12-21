//! Thème visuel : graphite (par défaut) ou bleu nuit (inspiré de JCF Portable), accent bleu vif et orange ; polices Inter et JetBrains Mono.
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

/// Mode terrain : noir sur blanc, contraste maximal pour lire en plein soleil (le mode nuit reste prioritaire)
static SUN: AtomicBool = AtomicBool::new(false);

pub fn sun() -> bool {
    SUN.load(Ordering::Relaxed) && !night()
}

pub fn set_sun(on: bool) {
    SUN.store(on, Ordering::Relaxed);
}

/// Aspect « graphite » (façade de poste : gris anthracite, afficheurs ambre) ; sinon bleu nuit
static GRAPHITE: AtomicBool = AtomicBool::new(true);

pub fn graphite() -> bool {
    GRAPHITE.load(Ordering::Relaxed)
}

pub fn set_graphite(on: bool) {
    GRAPHITE.store(on, Ordering::Relaxed);
}

#[allow(non_snake_case)]
#[inline]
pub fn BG() -> Color32 {
    if sun() {
        return Color32::from_rgb(255, 255, 255);
    }
    if night() {
        Color32::from_rgb(8, 2, 2)
    } else if graphite() {
        Color32::from_rgb(29, 35, 43)
    } else {
        Color32::from_rgb(5, 19, 42)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn PANEL() -> Color32 {
    if sun() {
        return Color32::from_rgb(250, 250, 248);
    }
    if night() {
        Color32::from_rgb(14, 4, 4)
    } else if graphite() {
        Color32::from_rgb(33, 40, 49)
    } else {
        Color32::from_rgb(7, 26, 53)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn CARD() -> Color32 {
    if sun() {
        return Color32::from_rgb(255, 255, 255);
    }
    if night() {
        Color32::from_rgb(24, 6, 6)
    } else if graphite() {
        Color32::from_rgb(40, 48, 58)
    } else {
        Color32::from_rgb(11, 40, 78)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn BORDER() -> Color32 {
    if sun() {
        return Color32::from_rgb(20, 20, 20);
    }
    if night() {
        Color32::from_rgb(110, 20, 16)
    } else if graphite() {
        Color32::from_rgb(80, 92, 107)
    } else {
        Color32::from_rgb(31, 111, 194)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn TEXT() -> Color32 {
    if sun() {
        return Color32::from_rgb(0, 0, 0);
    }
    if night() {
        Color32::from_rgb(230, 70, 55)
    } else if graphite() {
        Color32::from_rgb(236, 239, 242)
    } else {
        Color32::from_rgb(234, 244, 255)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn MUTED() -> Color32 {
    if sun() {
        return Color32::from_rgb(55, 55, 55);
    }
    if night() {
        Color32::from_rgb(150, 50, 40)
    } else if graphite() {
        Color32::from_rgb(170, 180, 192)
    } else {
        Color32::from_rgb(160, 190, 225)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn ACCENT() -> Color32 {
    if sun() {
        return Color32::from_rgb(0, 60, 200);
    }
    if night() {
        Color32::from_rgb(200, 45, 30)
    } else if graphite() {
        Color32::from_rgb(92, 156, 228)
    } else {
        Color32::from_rgb(29, 140, 240)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn CYAN() -> Color32 {
    if sun() {
        return Color32::from_rgb(0, 50, 170);
    }
    if night() {
        Color32::from_rgb(240, 110, 80)
    } else if graphite() {
        Color32::from_rgb(247, 190, 92)
    } else {
        Color32::from_rgb(80, 220, 255)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn GREEN() -> Color32 {
    if sun() {
        return Color32::from_rgb(0, 115, 0);
    }
    if night() {
        Color32::from_rgb(200, 120, 40)
    } else if graphite() {
        Color32::from_rgb(88, 196, 96)
    } else {
        Color32::from_rgb(63, 185, 80)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn AMBER() -> Color32 {
    if sun() {
        return Color32::from_rgb(150, 85, 0);
    }
    if night() {
        Color32::from_rgb(220, 120, 40)
    } else if graphite() {
        Color32::from_rgb(247, 190, 92)
    } else {
        Color32::from_rgb(240, 175, 40)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn ORANGE() -> Color32 {
    if sun() {
        return Color32::from_rgb(205, 70, 0);
    }
    if night() {
        Color32::from_rgb(235, 90, 40)
    } else if graphite() {
        Color32::from_rgb(240, 150, 48)
    } else {
        Color32::from_rgb(242, 140, 15)
    }
}
#[allow(non_snake_case)]
#[inline]
pub fn RED() -> Color32 {
    if sun() {
        return Color32::from_rgb(200, 0, 0);
    }
    if night() {
        Color32::from_rgb(255, 40, 30)
    } else if graphite() {
        Color32::from_rgb(240, 84, 72)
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
        if sun() {
            // mode terrain : gros caractères, grosses cibles, noir sur blanc
            s.text_styles = [
                (TextStyle::Small, FontId::proportional(16.0)),
                (TextStyle::Body, FontId::proportional(21.0)),
                (TextStyle::Button, FontId::proportional(22.0)),
                (TextStyle::Heading, FontId::proportional(30.0)),
                (TextStyle::Monospace, FontId::monospace(20.0)),
            ]
            .into();
            s.spacing.item_spacing = egui::vec2(12.0, 10.0);
            s.spacing.button_padding = egui::vec2(16.0, 10.0);
            s.spacing.interact_size.y = 44.0;
            let v = &mut s.visuals;
            *v = egui::Visuals::light();
            v.override_text_color = Some(TEXT());
            v.panel_fill = PANEL();
            v.window_fill = CARD();
            v.extreme_bg_color = BG();
            v.faint_bg_color = Color32::from_rgb(232, 232, 232);
            v.window_stroke = Stroke::new(2.0_f32, BORDER());
            v.selection.bg_fill = Color32::from_rgb(255, 214, 0);
            v.selection.stroke = Stroke::new(2.0_f32, Color32::BLACK);
            v.hyperlink_color = ACCENT();
            let r = egui::CornerRadius::same(8);
            let thick = Stroke::new(2.0_f32, Color32::BLACK);
            for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
                w.corner_radius = r;
                w.fg_stroke = thick;
            }
            v.widgets.noninteractive.bg_fill = PANEL();
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.5_f32, Color32::from_rgb(90, 90, 90));
            v.widgets.inactive.bg_fill = Color32::from_rgb(238, 238, 238);
            v.widgets.inactive.weak_bg_fill = Color32::from_rgb(238, 238, 238);
            v.widgets.inactive.bg_stroke = thick;
            v.widgets.hovered.bg_fill = Color32::from_rgb(255, 236, 150);
            v.widgets.hovered.weak_bg_fill = Color32::from_rgb(255, 236, 150);
            v.widgets.hovered.bg_stroke = Stroke::new(3.0_f32, Color32::BLACK);
            v.widgets.active.bg_fill = Color32::from_rgb(255, 214, 0);
            v.widgets.active.weak_bg_fill = Color32::from_rgb(255, 214, 0);
            v.widgets.active.bg_stroke = Stroke::new(3.0_f32, Color32::BLACK);
            return;
        }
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
        if graphite() && !night() {
            let c = |r, g, b| Color32::from_rgb(r, g, b);
            v.faint_bg_color = c(45, 54, 65);
            v.selection.bg_fill = Color32::from_rgba_unmultiplied(230, 160, 50, 90);
            v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
            v.extreme_bg_color = c(26, 32, 40);
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, c(62, 72, 84));
            v.widgets.inactive.bg_fill = c(52, 61, 72);
            v.widgets.inactive.weak_bg_fill = c(52, 61, 72);
            v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, c(84, 96, 110));
            v.widgets.hovered.bg_fill = c(66, 77, 90);
            v.widgets.hovered.weak_bg_fill = c(66, 77, 90);
            v.widgets.active.bg_fill = c(90, 104, 120);
            v.widgets.active.weak_bg_fill = c(90, 104, 120);
        }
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
    if graphite() && !night() && !sun() {
        // bouton principal façon façade : texte et cadre ambre sur fond sombre
        return egui::Button::new(egui::RichText::new(crate::i18n::tr(text.to_string()).to_uppercase()).strong().color(AMBER()))
            .fill(Color32::from_rgb(64, 54, 30))
            .stroke(Stroke::new(1.5_f32, AMBER()));
    }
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

/// Bande de titre des panneaux (aspect graphite)
#[allow(non_snake_case)]
pub fn TITLEBAR() -> Color32 {
    if sun() {
        Color32::from_rgb(225, 225, 225)
    } else if night() {
        Color32::from_rgb(34, 8, 8)
    } else if graphite() {
        Color32::from_rgb(53, 63, 76)
    } else {
        Color32::from_rgb(14, 52, 98)
    }
}

/// Fond des afficheurs (fréquence, waterfall, tension…)
#[allow(non_snake_case)]
pub fn INSET() -> Color32 {
    if sun() {
        Color32::from_rgb(245, 245, 245)
    } else if night() {
        Color32::from_rgb(10, 2, 2)
    } else if graphite() {
        Color32::from_rgb(22, 27, 33)
    } else {
        Color32::from_rgb(6, 22, 46)
    }
}

/// Cadre sombre d'un afficheur
pub fn inset() -> egui::Frame {
    egui::Frame::new()
        .fill(INSET())
        .stroke(Stroke::new(1.0_f32, BORDER()))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 6))
}

/// Panneau à bande de titre, comme sur une façade : « TITRE » puis le contenu.
/// width : largeur imposée du contenu (None : toute la place disponible)
pub fn titled<R>(ui: &mut egui::Ui, title: &str, width: Option<f32>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD())
        .stroke(Stroke::new(1.0_f32, BORDER()))
        .corner_radius(egui::CornerRadius::same(8))
        .show(ui, |ui| ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = width.map(|w| w + 20.0).unwrap_or_else(|| ui.available_width());
            let (r, _) = ui.allocate_exact_size(egui::vec2(w, 26.0), egui::Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, TITLEBAR());
            p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0_f32, BORDER()));
            p.text(
                r.left_center() + egui::vec2(12.0, 0.0),
                egui::Align2::LEFT_CENTER,
                crate::i18n::tr(title).to_uppercase(),
                FontId::proportional(13.5),
                TEXT(),
            );
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    if let Some(w) = width {
                        ui.set_width(w);
                    }
                    add(ui)
                })
                .inner
        }).inner)
        .inner
}

/// Zone de l'écran du logiciel (mise à jour à chaque image) : les fenêtres d'outils s'ouvrent à cette taille
static SCREEN: std::sync::Mutex<Option<egui::Rect>> = std::sync::Mutex::new(None);

pub fn set_screen(r: egui::Rect) {
    *SCREEN.lock().unwrap() = Some(r);
}

/// Rectangle d'une fenêtre ouverte « à la taille de l'écran » : sous la barre de menus, au-dessus de la barre d'état
pub fn full_rect() -> egui::Rect {
    let r = SCREEN.lock().unwrap().unwrap_or(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 760.0)));
    egui::Rect::from_min_max(egui::pos2(r.left() + 8.0, r.top() + 30.0), egui::pos2(r.right() - 8.0, r.bottom() - 34.0))
}
