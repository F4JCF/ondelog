//! Fenêtre Station › GPS : réglage du récepteur, position, locator (manuel ou automatique) et références
//! d'activation les plus proches (parc, sommet, réserve…), pour créer l'activation en un clic.
use eframe::egui::{self, RichText};

use crate::{db, refs, theme};

#[derive(Default)]
pub struct GpsUi {
    pub open: bool,
    ports: Vec<String>,
    /// références proches calculées pour ce locator (on ne recalcule qu'au changement)
    near_for: String,
    near: Vec<(refs::RefInfo, f64)>,
    /// dernier locator appliqué automatiquement
    applied: String,
}

impl super::App {
    /// Où va le locator : l'activation en cours, sinon le profil de station actif
    fn grid_target(&self) -> String {
        match (self.active_op(), self.active_profile()) {
            (Some(o), _) => format!("l'opération « {} »", if o.title.is_empty() { &o.refs } else { &o.title }),
            (None, Some(p)) => format!("le profil « {} »", p.name),
            _ => String::new(),
        }
    }

    /// Écrit le locator dans l'activation en cours (sinon dans le profil actif) ; renvoie true si modifié
    pub(crate) fn apply_grid(&mut self, grid: &str) -> bool {
        if let Some(mut o) = self.active_op().cloned() {
            if o.my_gridsquare.eq_ignore_ascii_case(grid) {
                return false;
            }
            o.my_gridsquare = grid.to_string();
            self.db.save_operation(&mut o);
        } else if let Some(mut p) = self.active_profile().cloned() {
            if p.my_gridsquare.eq_ignore_ascii_case(grid) {
                return false;
            }
            p.my_gridsquare = grid.to_string();
            self.db.save_profile(&mut p);
        } else {
            return false;
        }
        self.local_changed();
        true
    }

    /// Mise à jour automatique du locator (appelée à chaque image)
    pub(crate) fn gps_tick(&mut self) {
        let cfg = self.shared.settings();
        if !cfg.gps_auto_grid || cfg.gps_source == "none" {
            return;
        }
        let fix = self.shared.status.lock().unwrap().gps.clone();
        if let Some(f) = fix {
            let g = f.grid();
            if g != self.gps_ui.applied {
                self.gps_ui.applied = g.clone();
                if self.apply_grid(&g) {
                    self.toast(format!("Locator mis à jour par le GPS : {g}"));
                }
            }
        }
    }

    pub(crate) fn gps_window(&mut self, ctx: &egui::Context) {
        if !self.gps_ui.open {
            return;
        }
        let mut open = true;
        let mut s = self.shared.settings();
        let before = s.clone();
        let (fix, msg) = {
            let st = self.shared.status.lock().unwrap();
            (st.gps.clone(), st.gps_msg.clone())
        };
        let target = self.grid_target();
        let cur_grid = self
            .active_op()
            .map(|o| o.my_gridsquare.clone())
            .filter(|g| !g.is_empty())
            .or_else(|| self.active_profile().map(|p| p.my_gridsquare.clone()))
            .unwrap_or_default();
        // références proches (recalculées quand la position change de carré de 6 caractères)
        if let Some(f) = &fix {
            let g = f.grid();
            if g != self.gps_ui.near_for {
                self.gps_ui.near_for = g;
                self.gps_ui.near = self.refdb.as_ref().map(|db| db.nearest(f.lat, f.lon, 10)).unwrap_or_default();
            }
        }
        let mut set_grid: Option<String> = None;
        let mut new_op: Option<db::Operation> = None;
        let mut add_ref: Option<String> = None;
        let op = self.active_op().cloned();
        egui::Window::new(crate::i18n::tr("📍 GPS et références proches"))
            .id(egui::Id::new("gps_win"))
            .open(&mut open)
            .default_width(560.0)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                theme::section(ui, "Récepteur");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut s.gps_source, "none".to_string(), crate::i18n::tr("Aucun"));
                    ui.radio_value(&mut s.gps_source, "nmea".to_string(), crate::i18n::tr("GPS USB / série (NMEA)"));
                    ui.radio_value(&mut s.gps_source, "gpsd".to_string(), crate::i18n::tr("gpsd (Linux)"));
                });
                match s.gps_source.as_str() {
                    "nmea" => {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Port"));
                            egui::ComboBox::from_id_salt("gps_port")
                                .selected_text(if s.gps_port.is_empty() { crate::i18n::tr("à choisir") } else { s.gps_port.clone() })
                                .width(170.0)
                                .show_ui(ui, |ui| {
                                    for p in &self.gps_ui.ports {
                                        ui.selectable_value(&mut s.gps_port, p.clone(), p);
                                    }
                                });
                            if ui.small_button("⟳").on_hover_text(crate::i18n::tr("Relire la liste des ports")).clicked() {
                                self.gps_ui.ports = crate::gps::ports();
                            }
                            ui.label(crate::i18n::tr("Vitesse"));
                            egui::ComboBox::from_id_salt("gps_baud").selected_text(s.gps_baud.to_string()).width(80.0).show_ui(ui, |ui| {
                                for b in [4800u32, 9600, 19200, 38400, 57600, 115200] {
                                    ui.selectable_value(&mut s.gps_baud, b, b.to_string());
                                }
                            });
                        });
                        ui.label(
                            RichText::new(crate::i18n::tr("Souris GPS USB (u-blox, BU-353…) : 4800 ou 9600 bauds en général. Sous Linux, le port est /dev/ttyACM0 ou /dev/ttyUSB0."))
                                .small()
                                .color(theme::MUTED()),
                        );
                    }
                    "gpsd" => {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Hôte et port"));
                            ui.add(egui::TextEdit::singleline(&mut s.gps_host).hint_text("127.0.0.1:2947").desired_width(180.0));
                        });
                    }
                    _ => {}
                }
                ui.separator();
                theme::section(ui, "Position");
                match &fix {
                    Some(f) => {
                        let g = f.grid();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&g).monospace().size(30.0).strong().color(theme::CYAN()));
                            ui.vertical(|ui| {
                                ui.label(format!("{:.5}°  {:.5}°", f.lat, f.lon).replace('.', crate::i18n::comma()));
                                let mut extra = vec![];
                                if let Some(a) = f.alt {
                                    extra.push(format!("{a:.0} m"));
                                }
                                if let Some(n) = f.sats {
                                    extra.push(crate::i18n::tr(format!("{n} satellites")));
                                }
                                if !f.time.is_empty() {
                                    extra.push(format!("{} UTC", f.time));
                                }
                                ui.label(RichText::new(extra.join("  ·  ")).small().color(theme::MUTED()));
                            });
                        });
                        if !target.is_empty() {
                            ui.horizontal(|ui| {
                                let same = cur_grid.eq_ignore_ascii_case(&g);
                                if ui
                                    .add_enabled(!same, egui::Button::new(crate::i18n::tr(format!("Mettre {g} dans {target}"))))
                                    .clicked()
                                {
                                    set_grid = Some(g.clone());
                                }
                                if same {
                                    ui.label(RichText::new(crate::i18n::tr("✔ locator à jour")).color(theme::GREEN()));
                                } else if !cur_grid.is_empty() {
                                    ui.label(RichText::new(crate::i18n::tr(format!("(actuel : {cur_grid})"))).color(theme::MUTED()));
                                }
                            });
                        }
                    }
                    None => {
                        let m = if msg.is_empty() { "Pas de GPS réglé." } else { msg.as_str() };
                        ui.label(RichText::new(crate::i18n::tr(m)).color(theme::MUTED()));
                    }
                }
                ui.checkbox(&mut s.gps_auto_grid, crate::i18n::tr("Mettre à jour le locator automatiquement (activation en cours, sinon profil)"));
                ui.separator();
                theme::section(ui, "Références d'activation les plus proches");
                if fix.is_none() {
                    ui.label(RichText::new(crate::i18n::tr("Apparaissent dès que le GPS donne une position.")).color(theme::MUTED()));
                } else if self.gps_ui.near.is_empty() {
                    ui.label(
                        RichText::new(crate::i18n::tr("Aucune référence connue à moins de 300 km : téléchargez les listes (Opération › Données hors ligne)."))
                            .color(theme::MUTED()),
                    );
                } else {
                    egui::Grid::new("gps_near").striped(true).num_columns(5).show(ui, |ui| {
                        for (r, d) in &self.gps_ui.near {
                            ui.label(RichText::new(&r.program).small());
                            ui.label(RichText::new(&r.reference).monospace().strong());
                            ui.label(&r.name);
                            ui.label(dist_txt(*d));
                            ui.horizontal(|ui| {
                                if ui.small_button(crate::i18n::tr("Nouvelle activation")).clicked() {
                                    new_op = Some(db::Operation {
                                        program: r.program.clone(),
                                        refs: r.reference.clone(),
                                        title: format!("{} {}", r.reference, r.name).trim().to_string(),
                                        my_gridsquare: fix.as_ref().map(|f| f.grid()).unwrap_or_default(),
                                        ..Default::default()
                                    });
                                }
                                if let Some(o) = &op {
                                    let already = o.refs.split(',').any(|x| x.trim().eq_ignore_ascii_case(&r.reference));
                                    if o.program == r.program && !already && ui.small_button(crate::i18n::tr("+ à l'activation")).on_hover_text(crate::i18n::tr("Ajoute la référence à l'activation en cours (activation multiple)")).clicked() {
                                        add_ref = Some(r.reference.clone());
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr("Distances à vol d'oiseau jusqu'au point de référence du parc ou du sommet.")).small().color(theme::MUTED()));
                }
            });
        if s.gps_source != before.gps_source || s.gps_port != before.gps_port || s.gps_baud != before.gps_baud || s.gps_host != before.gps_host || s.gps_auto_grid != before.gps_auto_grid {
            if s.gps_source == "nmea" && self.gps_ui.ports.is_empty() {
                self.gps_ui.ports = crate::gps::ports();
            }
            self.gps_ui.applied.clear();
            s.save();
            *self.shared.settings.write().unwrap() = s;
        }
        if let Some(g) = set_grid {
            if self.apply_grid(&g) {
                self.toast(format!("Locator {g} enregistré"));
            }
        }
        if let Some(mut o) = new_op {
            let prof = self.active_profile().cloned().unwrap_or_default();
            o.station_callsign = prof.station_callsign.clone();
            o.operator = prof.operator.clone();
            o.tx_pwr = prof.tx_pwr.clone();
            if o.my_gridsquare.is_empty() {
                o.my_gridsquare = prof.my_gridsquare.clone();
            }
            self.new_operation(Some(o));
        }
        if let (Some(r), Some(mut o)) = (add_ref, op) {
            // passe par la fiche de l'opération : à l'enregistrement, les QSO déjà faits sont corrigés
            o.refs = format!("{},{}", o.refs.trim_end_matches(','), r).trim_start_matches(',').to_string();
            self.op_win = Some(o);
        }
        if !open {
            self.gps_ui.open = false;
        }
    }

    pub(crate) fn gps_open(&mut self) {
        self.gps_ui.open = true;
        self.gps_ui.ports = crate::gps::ports();
    }
}

fn dist_txt(km: f64) -> String {
    if km < 10.0 {
        format!("{km:.1} km").replace('.', crate::i18n::comma())
    } else {
        format!("{km:.0} km")
    }
}
