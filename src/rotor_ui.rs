//! Fenêtre « Rotor d'antenne » : rose des vents (clic = orienter), azimut lu, orientation vers le correspondant.
use super::{theme, App};
use crate::rotor::{Cmd, BACKENDS};
use eframe::egui::{self, Color32, RichText, Sense, Stroke, Vec2};

#[derive(Default)]
pub struct RotorUi {
    pub open: bool,
    ports: Vec<String>,
    manual: f64,
}

const POINTS: &[(&str, f64)] = &[("N", 0.0), ("NE", 45.0), ("E", 90.0), ("SE", 135.0), ("S", 180.0), ("SO", 225.0), ("O", 270.0), ("NO", 315.0)];

impl App {
    /// Correspondant visé : indicatif en cours de saisie, sinon QSO choisi sur la carte ; (indicatif, azimut, distance km)
    pub(crate) fn rotor_target(&self) -> Option<(String, f64, f64)> {
        let home = self.carte_home()?;
        let q = &self.form.q;
        let (call, pos) = if q.call.trim().len() >= 3 {
            (q.call.trim().to_uppercase(), crate::carte_ui::qso_pos(q)?)
        } else {
            let q = self.carte.picked.and_then(|i| self.qsos.get(i))?;
            (q.call.clone(), crate::carte_ui::qso_pos(q)?)
        };
        Some((call, crate::carte::bearing(home, pos), crate::carte::distance_km(home, pos)))
    }

    pub(crate) fn rotor_window(&mut self, ctx: &egui::Context) {
        if !self.rotor_ui.open {
            return;
        }
        let s = self.shared.settings();
        let mut ns = s.clone();
        let (az, target, moving, msg) = {
            let g = self.rotor.st.lock().unwrap();
            (g.az, g.target, g.moving, g.msg.clone())
        };
        let dx = self.rotor_target();
        let mut goto: Option<f64> = None;
        let mut stop = false;
        let mut open = true;
        egui::Window::new(crate::i18n::tr("↻ Rotor d'antenne")).open(&mut open).default_size([620.0, 420.0]).resizable(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                // rose des vents
                let size = 300.0;
                let (resp, p) = ui.allocate_painter(Vec2::splat(size), Sense::click());
                let c = resp.rect.center();
                let r = size / 2.0 - 22.0;
                let at = |deg: f64, rr: f32| {
                    let a = (deg as f32).to_radians();
                    c + Vec2::new(a.sin(), -a.cos()) * rr
                };
                p.circle_filled(c, r, theme::CARD());
                p.circle_stroke(c, r, Stroke::new(1.5_f32, theme::BORDER()));
                p.circle_stroke(c, r * 0.66, Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(160, 190, 225, 40)));
                p.circle_stroke(c, r * 0.33, Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(160, 190, 225, 40)));
                for k in 0..36 {
                    let d = k as f64 * 10.0;
                    let inner = if k % 3 == 0 { r - 10.0 } else { r - 5.0 };
                    p.line_segment([at(d, inner), at(d, r)], Stroke::new(1.0_f32, theme::MUTED()));
                }
                for (l, d) in POINTS {
                    let col = if *l == "N" { theme::RED() } else { theme::TEXT() };
                    let font = egui::FontId::proportional(if l.len() == 1 { 15.0 } else { 11.0 });
                    p.text(at(*d, r + 12.0), egui::Align2::CENTER_CENTER, *l, font, col);
                }
                // correspondant : chemin court (orange) et chemin long (pointillés)
                if let Some((_, b, _)) = &dx {
                    p.line_segment([c, at(*b, r)], Stroke::new(1.0_f32, theme::ORANGE()));
                    p.circle_filled(at(*b, r), 5.0, theme::ORANGE());
                    let lp = (b + 180.0) % 360.0;
                    p.add(egui::Shape::dashed_line(&[c, at(lp, r)], Stroke::new(1.0_f32, theme::ORANGE()), 4.0, 4.0));
                }
                if let Some(t) = target {
                    p.add(egui::Shape::dashed_line(&[c, at(t, r - 4.0)], Stroke::new(2.0_f32, theme::AMBER()), 6.0, 4.0));
                }
                if let Some(a) = az {
                    let tip = at(a, r - 14.0);
                    p.line_segment([c, tip], Stroke::new(4.0_f32, theme::CYAN()));
                    p.circle_filled(tip, 6.0, theme::CYAN());
                }
                p.circle_filled(c, 5.0, theme::TEXT());
                // clic : orienter vers ce point
                if let Some(h) = resp.hover_pos() {
                    let v = h - c;
                    if v.length() > 12.0 && v.length() < r + 6.0 {
                        let d = (v.x.atan2(-v.y).to_degrees() as f64 + 360.0) % 360.0;
                        p.text(resp.rect.right_bottom() - Vec2::new(4.0, 4.0), egui::Align2::RIGHT_BOTTOM, format!("{d:.0}°"), egui::FontId::monospace(12.0), theme::MUTED());
                        if resp.clicked() {
                            goto = Some(d.round());
                        }
                    }
                }
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("AZIMUT")).small().color(theme::MUTED()));
                    ui.label(RichText::new(crate::i18n::tr(az.map(|a| format!("{:03.0}°", a.rem_euclid(360.0))).unwrap_or_else(|| "—".into()))).size(40.0).monospace().color(theme::CYAN()));
                    if let Some(t) = target {
                        ui.label(RichText::new(crate::i18n::tr(format!("vers {t:03.0}°{}", if moving { " … rotation" } else { "" }))).color(theme::AMBER()));
                    }
                    ui.add_space(8.0);
                    match &dx {
                        Some((call, b, km)) => {
                            ui.label(RichText::new(crate::i18n::tr(format!("{call} · {km:.0} km"))).strong().color(theme::ORANGE()));
                            ui.horizontal(|ui| {
                                if ui.add(theme::primary(&format!("Chemin court {b:03.0}°"))).clicked() {
                                    goto = Some(b.round());
                                }
                                let lp = (b + 180.0) % 360.0;
                                if ui.button(crate::i18n::tr(format!("Chemin long {lp:03.0}°"))).clicked() {
                                    goto = Some(lp.round());
                                }
                            });
                        }
                        None => {
                            ui.label(RichText::new(crate::i18n::tr("Tapez un indicatif dans la saisie (ou choisissez un QSO sur la carte) pour viser le correspondant.")).small().color(theme::MUTED()));
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.rotor_ui.manual).range(0.0..=359.0).suffix("°").speed(1.0));
                        if ui.button(crate::i18n::tr("Aller")).clicked() {
                            goto = Some(self.rotor_ui.manual);
                        }
                        let b = egui::Button::new(RichText::new(crate::i18n::tr("■ Stop")).strong().color(theme::tint(Color32::WHITE))).fill(theme::RED());
                        if ui.add(b).clicked() {
                            stop = true;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (l, d) in POINTS {
                            if ui.small_button(crate::i18n::tr(*l)).clicked() {
                                goto = Some(*d);
                            }
                        }
                    });
                    ui.add_space(6.0);
                    if ns.rot_backend == "none" {
                        ui.label(RichText::new(crate::i18n::tr("Aucun rotor choisi : voir Réglages ci-dessous.")).color(theme::AMBER()));
                    } else if !msg.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(&msg)).color(theme::AMBER()));
                    } else if az.is_some() {
                        ui.label(RichText::new(crate::i18n::tr("Rotor connecté")).color(theme::GREEN()));
                    }
                });
            });
            ui.label(RichText::new(crate::i18n::tr("Clic sur la rose : orienter l'antenne vers ce point. En orange : le correspondant (trait plein : chemin court).")).small().color(theme::MUTED()));
            egui::CollapsingHeader::new(crate::i18n::tr("Réglages du rotor")).default_open(s.rot_backend == "none").show(ui, |ui| {
                egui::Grid::new("rotg").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Interface"));
                    let cur = BACKENDS.iter().find(|b| b.0 == ns.rot_backend).map(|b| b.1).unwrap_or(BACKENDS[0].1);
                    egui::ComboBox::from_id_salt("rotb").width(330.0).selected_text(crate::i18n::tr(cur)).show_ui(ui, |ui| {
                        for (k, l) in BACKENDS {
                            ui.selectable_value(&mut ns.rot_backend, k.to_string(), crate::i18n::tr(*l));
                        }
                    });
                    ui.end_row();
                    if ns.rot_backend == "rotctld" {
                        ui.label(crate::i18n::tr("Hôte et port"));
                        ui.horizontal(|ui| {
                            ui.add_sized([140.0, 22.0], egui::TextEdit::singleline(&mut ns.rot_host));
                            ui.add(egui::DragValue::new(&mut ns.rot_tcp).range(1..=65535));
                        });
                        ui.end_row();
                    } else if ns.rot_backend != "none" {
                        ui.label(crate::i18n::tr("Port série"));
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("rotp").width(200.0).selected_text(crate::i18n::tr(if ns.rot_port.is_empty() { "à choisir" } else { ns.rot_port.as_str() })).show_ui(ui, |ui| {
                                for p in &self.rotor_ui.ports {
                                    ui.selectable_value(&mut ns.rot_port, p.clone(), crate::i18n::tr(p));
                                }
                            });
                            if ui.button("⟳").on_hover_text(crate::i18n::tr("Rechercher les ports")).clicked() || self.rotor_ui.ports.is_empty() {
                                self.rotor_ui.ports = serialport::available_ports().map(|v| v.into_iter().map(|p| p.port_name).collect()).unwrap_or_default();
                            }
                        });
                        ui.end_row();
                        ui.label(crate::i18n::tr("Vitesse"));
                        egui::ComboBox::from_id_salt("rotbd").selected_text(crate::i18n::tr(ns.rot_baud.to_string())).show_ui(ui, |ui| {
                            for b in [1200u32, 2400, 4800, 9600, 19200, 38400, 57600, 115200] {
                                ui.selectable_value(&mut ns.rot_baud, b, crate::i18n::tr(b.to_string()));
                            }
                        });
                        ui.end_row();
                    }
                    if ns.rot_backend == "gs232" || ns.rot_backend == "rotctld" {
                        ui.label("");
                        ui.checkbox(&mut ns.rot_elev, crate::i18n::tr("Rotor azimut + élévation (satellites)"));
                        ui.end_row();
                    }
                });
                ui.label(RichText::new(crate::i18n::tr("GS-232 : contrôleurs Yaesu avec interface GS-232A/B, ERC, K3NG, et la plupart des interfaces USB de rotor (9600 bauds en général). Autres rotors : lancez rotctld de Hamlib (rotctld -m <modèle> -r <port>) et choisissez « rotctld ».")).small().color(theme::MUTED()));
            });
        });
        if ns != s {
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        }
        if let Some(a) = goto {
            self.rotor_ui.manual = a;
            self.rotor.send(Cmd::Goto(a));
        }
        if stop {
            self.rotor.send(Cmd::Stop);
        }
        if !open {
            self.rotor_ui.open = false;
        }
    }
}

/// Petit bouton « orienter » pour la carte : renvoie true si cliqué
pub fn rotate_button(ui: &mut egui::Ui, az: f64) -> bool {
    ui.add(egui::Button::new(RichText::new(crate::i18n::tr(format!("↻ Antenne vers {az:03.0}°"))).color(theme::AMBER()))).clicked()
}
