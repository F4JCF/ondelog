//! Façade de la station (haut de la fenêtre principale), sur le modèle d'une façade de poste :
//! bandeau (opération, VFO A/B, GPS, poste, horloge), panneau « fréquence et mesures » (afficheur de fréquence,
//! plan de bandes, mini waterfall, galvanomètres à aiguille S/ROS/PO, tension et courant) et panneau Audio / DSP.
use eframe::egui::{self, Color32, RichText, Stroke};

use crate::{cat, contest, refs, settings::Settings, theme};

/// Petite étiquette en capitales au-dessus d'une valeur
pub fn plate(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(crate::i18n::tr(text).to_uppercase()).size(11.0).color(theme::MUTED()));
}

/// Cadre d'un bloc du bandeau
/// Case de taille fixe : le contenu ne peut ni l'agrandir ni déborder (il est rogné)
fn cell(ui: &mut egui::Ui, size: egui::Vec2, layout: egui::Layout, add: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child);
}

fn block() -> egui::Frame {
    theme::card().corner_radius(8).inner_margin(egui::Margin::symmetric(12, 6))
}

/// Texte en gras simulé (deux passages décalés), pour les grands afficheurs
fn bold_text(ui: &mut egui::Ui, text: &str, size: f32, col: Color32) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(size), col);
    let (rect, r) = ui.allocate_exact_size(g.size() + egui::vec2(1.0, 0.0), egui::Sense::hover());
    ui.painter().galley(rect.min + egui::vec2(0.7, 0.0), g.clone(), col);
    ui.painter().galley(rect.min, g, col);
    r
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Galvanomètre à aiguille façon cadran ivoire. frac : position de l'aiguille 0..1 (None : au repos).
#[allow(clippy::too_many_arguments)]
pub fn gauge(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    id: &str,
    big: &str,
    sub: &str,
    caption: &str,
    frac: Option<f32>,
    ticks: &[(f32, &str)],
    red_from: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let target = frac.unwrap_or(0.0).clamp(0.0, 1.05);
    let f = ui.ctx().animate_value_with_time(egui::Id::new(("gauge", id)), target, 0.18);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter_at(rect.expand(1.0));
    let t = theme::tint;
    // boîtier noir à bords arrondis
    // boîtier pas plus haut que large (un peu moins), centré dans la place disponible
    let room_h = rect.height() - 22.0;
    let case_h = room_h.min(rect.width() * 0.86);
    let case = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.top() + (room_h - case_h) / 2.0), egui::vec2(rect.width(), case_h));
    p.rect_filled(case, 10.0, t(Color32::from_rgb(20, 22, 26)));
    p.rect_stroke(case, 10.0, Stroke::new(1.5_f32, t(Color32::from_rgb(88, 96, 106))), egui::StrokeKind::Inside);
    let face = case.shrink(9.0);
    // cadran ivoire : plus clair au centre, plus chaud vers les bords
    let (c_in, c_out) = if theme::sun() {
        (Color32::WHITE, Color32::from_rgb(235, 235, 235))
    } else {
        (t(Color32::from_rgb(253, 242, 208)), t(Color32::from_rgb(206, 174, 112)))
    };
    let mut mesh = egui::Mesh::default();
    let (nx, ny) = (18usize, 10usize);
    let ctr = egui::pos2(face.center().x, face.top() + face.height() * 0.62);
    let norm = egui::vec2(face.width() * 0.62, face.height() * 0.85);
    for j in 0..=ny {
        for i in 0..=nx {
            let pos = egui::pos2(face.left() + face.width() * i as f32 / nx as f32, face.top() + face.height() * j as f32 / ny as f32);
            let d = ((pos - ctr) / norm).length();
            mesh.colored_vertex(pos, lerp(c_in, c_out, d * d));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let a = (j * (nx + 1) + i) as u32;
            let b = a + 1;
            let c = a + (nx + 1) as u32;
            let d = c + 1;
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(b, d, c);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    // bord du cadran (arrondit les coins du dégradé)
    p.rect_stroke(face.expand(2.0), 6.0, Stroke::new(4.0_f32, t(Color32::from_rgb(20, 22, 26))), egui::StrokeKind::Inside);
    p.rect_stroke(face, 4.0, Stroke::new(1.0_f32, t(Color32::from_rgb(60, 52, 40))), egui::StrokeKind::Outside);

    let ink = t(Color32::from_rgb(30, 26, 22));
    let red = t(Color32::from_rgb(200, 40, 28));
    let half = 47f32.to_radians();
    let hub_r = (face.height() * 0.17).clamp(10.0, 22.0);
    let pivot = egui::pos2(face.center().x, face.bottom() + hub_r * 0.15);
    let r = ((face.width() / 2.0 - 12.0) / half.sin()).min((face.height() - 8.0) / 1.08).max(20.0);
    let at = |fr: f32, k: f32| {
        let a = -half + 2.0 * half * fr;
        pivot + egui::vec2(a.sin(), -a.cos()) * r * k
    };
    let arc = |from: f32, to: f32, k: f32| -> Vec<egui::Pos2> { (0..=48).map(|i| at(from + (to - from) * i as f32 / 48.0, k)).collect() };
    p.add(egui::Shape::line(arc(0.0, 1.0, 0.92), Stroke::new(1.4_f32, ink)));
    if red_from < 1.0 {
        p.add(egui::Shape::line(arc(red_from, 1.0, 0.95), Stroke::new(5.0_f32, red)));
    }
    for i in 0..=40 {
        let fr = i as f32 / 40.0;
        let c = if fr >= red_from && red_from < 1.0 { red } else { ink };
        p.line_segment([at(fr, 0.92), at(fr, 0.97)], Stroke::new(0.8_f32, c));
    }
    let fsz = (r * 0.11).clamp(9.0, 12.5);
    for (fr, lab) in ticks {
        let c = if *fr >= red_from - 1e-3 && red_from < 1.0 { red } else { ink };
        p.line_segment([at(*fr, 0.88), at(*fr, 1.0)], Stroke::new(1.5_f32, c));
        p.text(at(*fr, 0.79), egui::Align2::CENTER_CENTER, *lab, egui::FontId::proportional(fsz), c);
    }
    // pas de grand libellé au centre du cadran (retiré à sa demande) : le nom est sous le galvanomètre
    let _ = big;
    if !sub.is_empty() {
        p.text(pivot - egui::vec2(0.0, r * 0.33), egui::Align2::CENTER_CENTER, sub, egui::FontId::proportional(fsz), ink);
    }
    // aiguille noire et moyeu sombre en demi-cercle
    p.line_segment([pivot, at(f.min(1.04), 0.99)], Stroke::new(2.2_f32, t(Color32::from_rgb(12, 12, 14))));
    let face_clip = ui.painter_at(face);
    face_clip.circle_filled(pivot, hub_r, t(Color32::from_rgb(24, 25, 28)));
    face_clip.circle_stroke(pivot, hub_r, Stroke::new(1.0_f32, t(Color32::from_rgb(80, 80, 84))));
    face_clip.circle_filled(pivot - egui::vec2(0.0, hub_r * 0.45), hub_r * 0.28, t(Color32::from_rgb(150, 150, 152)));
    p.text(egui::pos2(rect.center().x, case.bottom() + 11.0), egui::Align2::CENTER_CENTER, caption, egui::FontId::proportional(12.5), theme::TEXT());
    resp
}

/// Petit afficheur numérique (tension, courant)
/// Vignette « Batterie ext. » : pourcentage, barre et autonomie estimée
fn ext_battery_box(ui: &mut egui::Ui, e: &crate::battery::ExtBat, cfg: &Settings) {
    use crate::battery::ExtBat;
    ui.spacing_mut().item_spacing.y = 1.0;
    plate(ui, "Batterie ext.");
    let (txt, col) = crate::battery::ext_txt(e);
    let tip = match e {
        ExtBat::Mains => crate::i18n::tr("Tension au-dessus de 13,75 V : alimentation secteur ou batterie en charge."),
        ExtBat::Est { amps, .. } => crate::i18n::tr(format!(
            "Estimation d'après la tension au repos lue par le CAT, la capacité ({} Ah, {}) et une consommation moyenne de {} A (réception et part d'émission des 30 dernières minutes). Réglages : Paramètres › Général.",
            format!("{:.0}", cfg.ext_bat_ah),
            if cfg.ext_bat_chem == "plomb" { "plomb" } else { "LiFePO4" },
            format!("{amps:.1}").replace('.', crate::i18n::comma())
        )),
    };
    match e {
        ExtBat::Mains => {
            ui.label(RichText::new(txt).strong().color(col)).on_hover_text(tip);
        }
        ExtBat::Est { percent, .. } => {
            let mut parts = txt.splitn(2, " · ");
            let pc = parts.next().unwrap_or_default().to_string();
            let rest = parts.next().unwrap_or_default().to_string();
            let r = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(pc).size(14.5).strong().color(col));
                let w = (ui.available_width() - 2.0).max(20.0);
                let (bar, _) = ui.allocate_exact_size(egui::vec2(w, 9.0), egui::Sense::hover());
                let p = ui.painter();
                p.rect_stroke(bar, 2.0, Stroke::new(1.0_f32, theme::BORDER()), egui::StrokeKind::Inside);
                let mut f = bar.shrink(2.0);
                f.max.x = f.min.x + f.width() * (*percent as f32 / 100.0);
                p.rect_filled(f, 1.0, col);
            });
            r.response.on_hover_text(tip.clone());
            if !rest.is_empty() {
                ui.label(RichText::new(crate::i18n::tr(format!("autonomie {rest}"))).small().color(theme::TEXT())).on_hover_text(tip);
            }
        }
    }
}

fn readout(ui: &mut egui::Ui, w: f32, title: &str, val: &str, unit: &str, col: Color32, tip: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(RichText::new(crate::i18n::tr(title).to_uppercase()).size(12.5).color(theme::TEXT()));
        theme::inset()
            .inner_margin(egui::Margin::symmetric(10, 3))
            .show(ui, |ui| {
                ui.set_width(w - 20.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    bold_text(ui, &crate::i18n::tr(val), 24.0, col);
                    ui.label(RichText::new(unit).size(15.0).color(col));
                });
            })
            .response
            .on_hover_text(crate::i18n::tr(tip));
    });
}

const QRP: &[&str] = &["ic705", "ft817", "ft818", "kx3", "kx2"];

impl super::App {
    pub(crate) fn facade(&mut self, ctx: &egui::Context, rig: &Option<cat::RigState>, cfg: &Settings, wf_msg: &String, wf_max: f32) {
        egui::TopBottomPanel::top("station")
            .frame(egui::Frame::default().fill(theme::BG()).inner_margin(egui::Margin::same(8)))
            .show(ctx, |ui| {
                // largeur réelle de la fenêtre : rien ne doit pousser le panneau au-delà
                let total = ui.ctx().screen_rect().width() - 16.0;
                ui.set_max_width(total);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.horizontal(|ui| self.facade_strip(ui, rig, cfg, total));
                ui.horizontal_top(|ui| {
                    // hauteur des galvanomètres : suit la hauteur de l'écran (petit portable : plus bas)
                    let sh = ui.ctx().screen_rect().height();
                    let h = (150.0 + (sh - 768.0) * 0.4).clamp(118.0, 200.0);
                    // panneau Audio / DSP plus large (à sa demande), sans rendre les galvanomètres trop petits
                    let audio_w = (total * 0.33).min(total - 52.0 - 935.0).clamp(300.0, 560.0);
                    let main_w = (total - audio_w - 52.0).max(760.0);
                    theme::titled(ui, "Poste · fréquence et mesures", Some(main_w), |ui| {
                        ui.set_height(h);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            // --- Afficheur de fréquence, plan de bandes, mini waterfall
                            ui.vertical(|ui| {
                                ui.set_width(372.0);
                                ui.spacing_mut().item_spacing.y = 6.0;
                                theme::inset().show(ui, |ui| {
                                    ui.set_width(352.0);
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        self.freq_pills(ui, rig, cfg, 2);
                                        match rig {
                                            Some(r) => self.freq_display(ui, r.freq),
                                            None => {
                                                bold_text(ui, "--.---.---", 46.0, theme::MUTED());
                                            }
                                        }
                                        ui.label(RichText::new("MHz").size(16.0).color(theme::TEXT()));
                                        self.freq_pills(ui, rig, cfg, 4);
                                    });
                                    self.freq_pills(ui, rig, cfg, 1 | 8);
                                    if let Some(r) = rig {
                                        if let Some(f) = crate::band_plan_bar(ui, r.freq, r.tx) {
                                            self.shared.rig_cmd(cat::RigCmd::Freq(f));
                                        }
                                    }
                                });
                                theme::inset().inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                                    let size = egui::vec2(362.0, (h - 128.0).clamp(22.0, 72.0));
                                    self.mini_wf(ui, size, rig, cfg, wf_max);
                                });
                            });
                            let (sep, _) = ui.allocate_exact_size(egui::vec2(1.0, h), egui::Sense::hover());
                            ui.painter().line_segment([sep.center_top(), sep.center_bottom()], Stroke::new(1.0_f32, theme::BORDER()));
                            // --- Galvanomètres
                            let gw = ((main_w - 372.0 - 1.0 - 116.0 - 56.0) / 3.0).clamp(105.0, 230.0);
                            let tx = rig.as_ref().map(|r| r.tx).unwrap_or(false);
                            let sz = egui::vec2(gw, h);
                            let sm = rig.as_ref().and_then(|r| if r.tx { None } else { r.smeter });
                            let s_frac = sm.map(|db| if db <= 0.0 { ((db + 54.0) / 54.0 * 0.6).max(0.0) } else { 0.6 + (db / 60.0).min(1.0) * 0.4 });
                            let s_txt = sm.map(|db| if db <= 0.0 { format!("S{}", ((db + 54.0) / 6.0).round().clamp(0.0, 9.0) as i32) } else { format!("S9+{db:.0}") });
                            let s_cap = format!("{} {}", crate::i18n::tr("S-MÈTRE"), s_txt.unwrap_or_default());
                            gauge(ui, sz, "s", "S", "S", s_cap.trim(), s_frac, &[(0.0, "1"), (0.2, "3"), (0.333, "5"), (0.467, "7"), (0.6, "9"), (0.733, "+20"), (0.867, "+40"), (1.0, "+60")], 0.6)
                                .on_hover_text(crate::i18n::tr("S-mètre (en réception)"));
                            let swr = rig.as_ref().and_then(|r| r.swr).filter(|_| tx);
                            let w_cap = match swr {
                                Some(v) => format!("{} {}", crate::i18n::tr("ROS"), format!("{v:.1}").replace('.', crate::i18n::comma())),
                                None => crate::i18n::tr("ROS"),
                            };
                            let fr = crate::swr_frac;
                            gauge(ui, sz, "swr", "ROS", "SWR", &w_cap, swr.map(fr), &[(0.0, "1"), (fr(1.5), "1,5"), (fr(2.0), "2"), (fr(3.0), "3"), (1.0, "∞")], fr(2.0))
                                .on_hover_text(crate::i18n::tr("Rapport d'ondes stationnaires (en émission)"));
                            let max_w = if QRP.contains(&cfg.cat_model.as_str()) { 10.0 } else { 100.0 };
                            let po = rig.as_ref().and_then(|r| r.po).filter(|_| tx);
                            let p_cap = match po {
                                Some(w) => format!("{} {w:.0} W", crate::i18n::tr("PUISSANCE")),
                                None => crate::i18n::tr("PUISSANCE"),
                            };
                            let lab: Vec<String> = (0..=4).map(|i| format!("{}", (max_w * i as f32 / 4.0).round())).collect();
                            let ticks: Vec<(f32, &str)> = lab.iter().enumerate().map(|(i, l)| (i as f32 / 4.0, l.as_str())).collect();
                            gauge(ui, sz, "po", "PO", &crate::i18n::tr("PUISSANCE"), &p_cap, po.map(|w| w / max_w), &ticks, 0.88)
                                .on_hover_text(crate::i18n::tr("Puissance de sortie (en émission, valeur approchée lue sur le galvanomètre du poste)"));
                            // --- Tension et courant
                            ui.vertical(|ui| {
                                ui.add_space(14.0);
                                let (v, na) = {
                                    let st = self.shared.status.lock().unwrap();
                                    (st.rig_volts, st.rig_volts_na)
                                };
                                let low = v.map(|v| v < cfg.bat_rig_low).unwrap_or(false);
                                let vt = v.map(|v| format!("{v:.1}").replace('.', crate::i18n::comma())).unwrap_or_else(|| "—".into());
                                let vtip = if na { "Ce poste ne donne pas sa tension par le CAT" } else { "Tension d'alimentation du poste (lue toutes les 20 s)" };
                                readout(ui, 104.0, "Tension (VD)", &vt, "V", if low { theme::RED() } else { theme::AMBER() }, vtip);
                                ui.add_space(14.0);
                                let id = rig.as_ref().and_then(|r| r.id).filter(|_| tx);
                                let it = id.map(|a| format!("{a:.1}").replace('.', crate::i18n::comma())).unwrap_or_else(|| "—".into());
                                readout(ui, 104.0, "Courant (ID)", &it, "A", theme::AMBER(), "Courant consommé en émission (valeur approchée lue sur le galvanomètre ID du poste)");
                            });
                        });
                    });
                    // --- Audio / DSP du poste, ou grand waterfall
                    let title = if cfg.station_audio { "Audio / DSP" } else { "Waterfall" };
                    let w = (total - main_w - 52.0).max(240.0);
                    theme::titled(ui, title, Some(w), |ui| {
                        self.wf_block(ui, egui::vec2(w, h), rig, cfg, wf_msg, wf_max);
                    });
                });
            });
    }

    /// Petit waterfall sous l'afficheur de fréquence, gradué en Hz (ou en kHz réels en USB)
    fn mini_wf(&mut self, ui: &mut egui::Ui, size: egui::Vec2, rig: &Option<cat::RigState>, cfg: &Settings, wf_max: f32) {
        let tex = self.wf_tex.as_ref().map(|t| t.id());
        match (cfg.wf_enabled, tex) {
            (true, Some(id)) => {
                let r = ui.add(egui::Image::new(egui::load::SizedTexture::new(id, size)).corner_radius(3.0));
                let p = ui.painter_at(r.rect);
                let usb = rig.as_ref().map(|g| g.mode.contains("USB")).unwrap_or(false);
                for k in 0..=2 {
                    let hz = wf_max * k as f32 / 2.0;
                    let x = r.rect.left() + r.rect.width() * k as f32 / 2.0;
                    let label = match rig {
                        Some(g) if usb => format!("{:.1}", g.freq * 1000.0 + hz as f64 / 1000.0),
                        _ => format!("{hz:.0}"),
                    };
                    let (al, dx) = match k {
                        0 => (egui::Align2::LEFT_BOTTOM, 3.0),
                        1 => (egui::Align2::CENTER_BOTTOM, 0.0),
                        _ => (egui::Align2::RIGHT_BOTTOM, -3.0),
                    };
                    p.text(egui::pos2(x + dx, r.rect.bottom() - 1.0), al, label, egui::FontId::monospace(9.5), Color32::from_white_alpha(190));
                }
                r.on_hover_text(crate::i18n::tr("Waterfall de l'audio du poste"));
            }
            _ => {
                ui.allocate_ui(size, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::tr(if cfg.wf_enabled { "Waterfall : démarrage de l'audio…" } else { "Waterfall désactivé : Paramètres › Waterfall" }))
                                .small()
                                .color(theme::MUTED()),
                        );
                    });
                });
            }
        }
    }

    /// Bandeau du haut : opération (ou station), VFO A/B, GPS, poste, horloge et propagation
    fn facade_strip(&mut self, ui: &mut egui::Ui, rig: &Option<cat::RigState>, cfg: &Settings, total: f32) {
        let h = 58.0;
        ui.spacing_mut().interact_size.y = 12.0;
        // vignettes toutes de la même taille (4 sur un écran large, 3 sans « Poste » sinon)
        let n = if total >= 1450.0 { 4.0 } else { 3.0 };
        let bw = ((total - (n - 1.0) * 8.0 - 4.0) / n - 26.0).floor();
        // --- Opération en cours ou station (+ autonomie de la batterie extérieure, à droite)
        let ext = self.ext_battery();
        block().show(ui, |ui| {
            cell(ui, egui::vec2(bw, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                let full = ui.max_rect();
                let mut left = full;
                if let Some(e) = &ext {
                    let bwid = 128.0_f32.min(full.width() * 0.4);
                    left.max.x -= bwid + 8.0;
                    let right = egui::Rect::from_min_max(egui::pos2(full.right() - bwid, full.top()), full.max);
                    let sep = right.left() - 4.0;
                    ui.painter().line_segment([egui::pos2(sep, full.top() + 4.0), egui::pos2(sep, full.bottom() - 4.0)], Stroke::new(1.0_f32, theme::BORDER()));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                        ext_battery_box(ui, e, cfg);
                    });
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                ui.set_clip_rect(left.intersect(ui.clip_rect()));
                ui.spacing_mut().item_spacing.y = 1.0;
                match self.active_op().cloned() {
                    Some(o) => {
                        let n = self.op_count(&o.uuid);
                        let thr = refs::program(&o.program).map(|p| p.threshold).unwrap_or(0) as usize;
                        plate(ui, "Opération en cours");
                        let title = if o.title.is_empty() { o.refs.clone() } else { o.title.clone() };
                        ui.add(egui::Label::new(RichText::new(crate::i18n::tr(format!("{title} — {}", o.station_callsign.to_uppercase()))).size(14.5).strong().color(theme::TEXT())).truncate());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(RichText::new(crate::i18n::tr(format!("{n} QSO ·"))).small());
                            let refs_txt = if contest::is_contest(&o) {
                                format!("Concours {} · prochain n° {:03}", o.refs, contest::next_serial(&self.qsos, &o.uuid))
                            } else {
                                format!("{} {}", o.program, o.refs)
                            };
                            ui.label(RichText::new(crate::i18n::tr(refs_txt)).small().strong().color(theme::ORANGE()));
                            if thr > 0 {
                                let c = if n >= thr { theme::GREEN() } else { theme::AMBER() };
                                ui.label(RichText::new(crate::i18n::tr(format!("{n}/{thr}"))).small().strong().color(c));
                                if n >= thr {
                                    ui.label(RichText::new(crate::i18n::tr("activation validée")).small().color(theme::GREEN()));
                                }
                            }
                        });
                    }
                    None => {
                        plate(ui, "Station");
                        let (call, name) = self.active_profile().map(|p| (p.station_callsign.to_uppercase(), p.name.clone())).unwrap_or_default();
                        ui.label(RichText::new(crate::i18n::tr(call)).size(14.5).strong().color(theme::TEXT()));
                        ui.label(RichText::new(crate::i18n::tr(format!("{name} · trafic courant"))).small().color(theme::MUTED()));
                    }
                }
                });
            });
        });
        // --- VFO A / VFO B
        block().show(ui, |ui| {
            cell(ui, egui::vec2(bw, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let vw = ((bw - 1.0 - 2.0 * ui.spacing().item_spacing.x) / 2.0).floor();
                let vfo = |ui: &mut egui::Ui, title: &str, f: Option<f64>, sub: &str, col: Color32| {
                    ui.allocate_ui_with_layout(egui::vec2(vw, h - 2.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.set_width(vw);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        plate(ui, title);
                        let t = f.map(|f| format!("{f:.3}")).unwrap_or_else(|| "—".into());
                        ui.label(RichText::new(crate::i18n::tr(t)).size(17.0).strong().color(col));
                        ui.label(RichText::new(crate::i18n::tr(sub)).small().color(theme::MUTED()));
                    });
                };
                let a = rig.as_ref().map(|r| r.freq);
                let sub_a = match rig {
                    Some(r) => format!("{} · {}", crate::bands::hamlib_mode(&r.mode), if r.tx { "émission" } else { "réception" }),
                    None => String::new(),
                };
                vfo(ui, "VFO A", a, &sub_a, theme::AMBER());
                let (sep, _) = ui.allocate_exact_size(egui::vec2(1.0, h - 8.0), egui::Sense::hover());
                ui.painter().line_segment([sep.center_top(), sep.center_bottom()], Stroke::new(1.0_f32, theme::BORDER()));
                let b = rig.as_ref().and_then(|r| r.vfo_b);
                vfo(ui, "VFO B", b, if b.is_some() { "" } else { "non lu par ce poste" }, if b.is_some() { theme::AMBER() } else { theme::MUTED() });
            });
        });
        // --- Poste (écran large seulement : l'état du CAT est aussi sous le VFO A et dans la barre d'état)
        if total >= 1450.0 { block().show(ui, |ui| {
            cell(ui, egui::vec2(bw, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                plate(ui, "Poste");
                let name = match cfg.rig_backend.as_str() {
                    "cat" => cat::model(&cfg.cat_model).name.to_string(),
                    "rigctld" => "Hamlib (rigctld)".into(),
                    "remote" => "Station distante".into(),
                    _ => "Non configuré".into(),
                };
                ui.label(RichText::new(crate::i18n::tr(name)).strong());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (dot, txt) = match rig {
                        Some(r) if r.tx => (theme::RED(), "Émission"),
                        Some(_) => (theme::GREEN(), "CAT actif"),
                        None => (theme::MUTED(), "CAT inactif"),
                    };
                    ui.label(RichText::new("●").color(dot));
                    ui.label(RichText::new(crate::i18n::tr(txt)).small());
                    if cfg.rig_backend == "cat" && !cfg.cat_port.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(format!("· {}", cfg.cat_port))).small().color(theme::MUTED()));
                    }
                });
            });
        });
        }
        // --- Horloge et propagation, calée à droite
        block().show(ui, |ui| {
                        cell(ui, egui::vec2(bw, h), egui::Layout::left_to_right(egui::Align::Min), |ui| self.clock_strip(ui));
        });
    }

    /// Horloge UTC, heure locale, locator et propagation
    fn clock_strip(&mut self, ui: &mut egui::Ui) {
        let now = chrono::Utc::now();
        let grid = self.active_profile().map(|p| p.my_gridsquare.clone()).unwrap_or_default();
        let (solar, solar_msg) = {
            let st = self.shared.status.lock().unwrap();
            (st.solar.clone(), st.solar_msg.clone())
        };
        ui.horizontal(|ui| {
            cell(ui, egui::vec2(104.0, 56.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                plate(ui, "Horloge UTC");
                bold_text(ui, &now.format("%H:%M:%S").to_string(), 22.0, theme::AMBER());
                ui.label(RichText::new(crate::i18n::tr(now.format("%Y-%m-%d").to_string())).small().color(theme::MUTED()));
            });
            ui.separator();
            let rw = ui.available_width().max(60.0);
            cell(ui, egui::vec2(rw, 56.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr(format!("Locale {}", chrono::Local::now().format("%H:%M")))).size(13.5));
                    if !grid.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(grid.to_uppercase())).monospace().strong().color(theme::AMBER()));
                    }
                });
                let day = crate::solar::is_day(&grid);
                match &solar {
                    Some(s) => {
                        let r = ui
                            .vertical(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(3.0, 1.0);
                                ui.horizontal(|ui| {
                                for (k, v) in [("SFI", &s.sfi), ("A", &s.a), ("K", &s.k), ("SN", &s.sn)] {
                                    ui.label(RichText::new(crate::i18n::tr(k)).small().color(theme::MUTED()));
                                    ui.label(RichText::new(crate::i18n::tr(v)).small().strong());
                                }
                                });
                                ui.horizontal(|ui| {
                                let when = if day { "day" } else { "night" };
                                for g in crate::solar::BAND_GROUPS {
                                    let cond = s.bands.get(&(g.to_string(), when.to_string())).map(|x| x.as_str()).unwrap_or("");
                                    let col = match cond {
                                        "Good" => theme::GREEN(),
                                        "Fair" => theme::AMBER(),
                                        "Poor" => theme::RED(),
                                        _ => theme::MUTED(),
                                    };
                                    ui.label(RichText::new(crate::i18n::tr(g.replace("m-", "-").replace('m', ""))).small());
                                    ui.label(RichText::new("●").small().color(col));
                                }
                                if ui.available_width() > 34.0 {
                                    ui.label(RichText::new(crate::i18n::tr(if day { "(jour)" } else { "(nuit)" })).small().color(theme::MUTED()));
                                }
                                });
                            })
                            .response;
                        let fr = |c: &str| match c {
                            "Good" => "bonne",
                            "Fair" => "moyenne",
                            "Poor" => "mauvaise",
                            _ => "?",
                        };
                        let details: Vec<String> = crate::solar::BAND_GROUPS
                            .iter()
                            .map(|g| {
                                let get = |t: &str| fr(s.bands.get(&(g.to_string(), t.to_string())).map(|x| x.as_str()).unwrap_or(""));
                                format!("{} : jour {}, nuit {}", g.replace("m-", "-"), get("day"), get("night"))
                            })
                            .collect();
                        let tip = format!(
                            "Flux solaire {}, indice A {}, indice K {}, taches {}, rayons X {}\nChamp géomagnétique : {}, bruit : {}\n\n{}\n\nSource hamqsl.com (N0NBH), mise à jour {}{}",
                            s.sfi, s.a, s.k, s.sn, s.xray, s.geomag, s.noise, details.join("\n"), s.updated,
                            if solar_msg.is_empty() { String::new() } else { format!("\n{solar_msg}") }
                        );
                        r.on_hover_text(crate::i18n::tr(tip));
                    }
                    None => {
                        ui.label(
                            RichText::new(crate::i18n::tr(if solar_msg.is_empty() { "Propagation : chargement…".to_string() } else { "Propagation indisponible".to_string() }))
                                .small()
                                .color(theme::MUTED()),
                        )
                        .on_hover_text(crate::i18n::tr(solar_msg));
                    }
                }
            });
        });
    }
}
