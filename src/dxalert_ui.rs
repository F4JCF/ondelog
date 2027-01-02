//! Alertes DX : fenêtre surgissante quand un spot annonce une entité ou une île qui manque, et réglages.
use super::{bands, draw_flag, dxcc, theme, App};
use crate::awards::Confirm;
use crate::dxalert::{Alert, Rules};
use eframe::egui::{self, RichText};

/// Bandes proposées pour la surveillance
const WATCH_BANDS: &[&str] = &["160m", "80m", "60m", "40m", "30m", "20m", "17m", "15m", "12m", "10m", "6m", "2m"];

impl App {
    pub(crate) fn dx_rules(&self) -> Rules {
        let s = self.shared.settings();
        Rules {
            new_entity: s.dx_alert_new,
            new_band: s.dx_alert_band,
            unconfirmed: s.dx_alert_unconf,
            iota: s.dx_alert_iota,
            bands: s.dx_alert_bands.clone(),
            confirm: Confirm { paper: true, lotw: true, eqsl: s.dx_alert_eqsl },
        }
    }

    /// Connexion au DX cluster choisi, avec l'indicatif du profil
    pub(crate) fn cluster_connect(&mut self, ctx: &egui::Context) {
        let host = self.shared.settings().dx_cluster;
        let call = self.active_profile().map(|p| p.station_callsign.clone()).unwrap_or_default();
        if call.trim().is_empty() {
            self.toast("Renseignez votre indicatif dans le profil de station");
        } else {
            self.spots.connect(&host, call.split('/').next().unwrap_or(&call), ctx.clone());
        }
    }

    /// Passe les nouveaux spots en revue ; connexion automatique au cluster au démarrage
    pub(crate) fn dxalert_tick(&mut self, ctx: &egui::Context) {
        let s = self.shared.settings();
        if s.dx_cluster_auto && !self.dxal.auto_tried && !self.spots.cluster_running() {
            self.dxal.auto_tried = true;
            if self.active_profile().map(|p| !p.station_callsign.trim().is_empty()).unwrap_or(false) {
                self.cluster_connect(ctx);
            }
        }
        if !s.dx_alert_on {
            return;
        }
        let spots: Vec<crate::spots::Spot> = {
            let g = self.spots.state.lock().unwrap();
            g.lists.values().flatten().cloned().collect()
        };
        if spots.is_empty() {
            return;
        }
        let r = self.dx_rules();
        if self.dxal.scan(&spots, &self.qsos, &r) {
            ctx.request_repaint();
        }
    }

    fn alert_row(&self, ui: &mut egui::Ui, a: &Alert, flags: (egui::TextureId, egui::Vec2)) -> bool {
        let mut tune = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::tr(a.why.badge())).strong().color(a.why.color()))
                .on_hover_text(crate::i18n::tr(a.why.label()));
            let e = dxcc::lookup(&a.spot.call);
            if let Some(e) = e {
                draw_flag(ui, flags, e.flag, 14.0);
            }
            ui.label(RichText::new(&a.spot.call).strong().size(16.0));
            ui.label(RichText::new(format!("{:.1}", a.spot.hz as f64 / 1000.0)).monospace().color(theme::CYAN()));
            ui.label(&a.spot.mode);
            let band = bands::band_for(a.spot.hz as f64 / 1e6).unwrap_or("");
            ui.label(RichText::new(band).color(theme::MUTED()));
            if let Some(e) = e {
                ui.label(&e.name);
            }
            if !a.spot.reference.is_empty() {
                ui.label(RichText::new(&a.spot.reference).color(theme::ORANGE()));
            }
            if ui.button(crate::i18n::tr("Accorder")).clicked() {
                tune = true;
            }
        });
        tune
    }

    pub(crate) fn dxalert_windows(&mut self, ctx: &egui::Context) {
        let flags = (self.flags.id(), self.flags.size_vec2());
        let mut tune: Option<crate::spots::Spot> = None;
        if !self.dxal.fresh.is_empty() {
            let mut open = true;
            let fresh = self.dxal.fresh.clone();
            let mut clear = false;
            egui::Window::new(crate::i18n::tr("📢 Alerte DX"))
                .id(egui::Id::new("dxalert_pop"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -40.0))
                .show(ctx, |ui| {
                    for a in fresh.iter().rev() {
                        ui.label(RichText::new(crate::i18n::tr(a.why.label())).small().color(a.why.color()));
                        if self.alert_row(ui, a, flags) {
                            tune = Some(a.spot.clone());
                        }
                        let c = if a.spot.comment.is_empty() { &a.spot.info } else { &a.spot.comment };
                        if !c.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr(format!("{} — {}", a.spot.spotter, c))).small().color(theme::MUTED()));
                        }
                        ui.separator();
                    }
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Toutes les alertes…")).clicked() {
                            self.dxal.win = true;
                            clear = true;
                        }
                        if ui.button(crate::i18n::tr("Fermer")).clicked() {
                            clear = true;
                        }
                    });
                });
            if !open || clear || tune.is_some() {
                self.dxal.fresh.clear();
            }
        }
        if self.dxal.win {
            let mut open = true;
            let mut s = self.shared.settings();
            let before = format!(
                "{}{}{}{}{}{}{}{:?}",
                s.dx_alert_on, s.dx_alert_new, s.dx_alert_band, s.dx_alert_unconf, s.dx_alert_iota, s.dx_alert_eqsl, s.dx_cluster_auto, s.dx_alert_bands
            );
            let mut connect = false;
            // seulement les alertes des bandes et des motifs cochés
            let rules = self.dx_rules();
            let log: Vec<Alert> = self.dxal.log.iter().filter(|a| rules.shows(a)).cloned().collect();
            egui::Window::new(crate::i18n::tr("📢 Alertes DX"))
                .open(&mut open)
                .default_size([720.0, 480.0])
                .resizable(true)
                .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                    ui.checkbox(&mut s.dx_alert_on, RichText::new(crate::i18n::tr("Alerter quand un spot annonce ce qui me manque")).strong());
                    ui.add_enabled_ui(s.dx_alert_on, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut s.dx_alert_new, crate::i18n::tr("nouvelle entité DXCC"));
                            ui.checkbox(&mut s.dx_alert_band, crate::i18n::tr("entité nouvelle sur la bande"));
                            ui.checkbox(&mut s.dx_alert_unconf, crate::i18n::tr("entité contactée mais jamais confirmée"));
                            ui.checkbox(&mut s.dx_alert_iota, crate::i18n::tr("nouvelle île IOTA"));
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(crate::i18n::tr("Confirmation : QSL papier et LoTW"));
                            ui.checkbox(&mut s.dx_alert_eqsl, crate::i18n::tr("et eQSL"));
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(crate::i18n::tr("Bandes surveillées :"));
                            let mut all = s.dx_alert_bands.is_empty();
                            if ui.checkbox(&mut all, crate::i18n::tr("toutes")).changed() && all {
                                s.dx_alert_bands.clear();
                            }
                            for b in WATCH_BANDS {
                                let mut on = s.dx_alert_bands.iter().any(|x| x == b);
                                if ui.toggle_value(&mut on, *b).changed() {
                                    if on {
                                        s.dx_alert_bands.push(b.to_string());
                                    } else {
                                        s.dx_alert_bands.retain(|x| x != b);
                                    }
                                }
                            }
                        });
                    });
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if self.spots.cluster_running() {
                            ui.label(RichText::new(crate::i18n::tr(format!("● DX cluster : {}", self.spots.state.lock().unwrap().cluster_msg))).color(theme::GREEN()));
                        } else {
                            ui.label(RichText::new(crate::i18n::tr("Le DX cluster n'est pas connecté : les alertes viennent surtout de lui.")).color(theme::ORANGE()));
                            if ui.add(theme::primary("Connecter")).clicked() {
                                connect = true;
                            }
                        }
                        ui.checkbox(&mut s.dx_cluster_auto, crate::i18n::tr("se connecter au démarrage"));
                    });
                    ui.label(RichText::new(crate::i18n::tr("Les spots POTA, WWFF et SOTA comptent aussi, quand la fenêtre des spots est ouverte. Le contacté et le confirmé viennent du suivi des diplômes (Station › Suivi des diplômes).")).small().color(theme::MUTED()));
                    ui.separator();
                    ui.label(RichText::new(crate::i18n::tr(format!("Alertes de la session ({})", log.len()))).strong());
                    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                        if log.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr("Aucune alerte pour l'instant.")).color(theme::MUTED()));
                        }
                        for a in log.iter().rev() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&a.when).monospace().color(theme::MUTED()));
                                if self.alert_row(ui, a, flags) {
                                    tune = Some(a.spot.clone());
                                }
                            });
                        }
                    });
                });
            let after = format!(
                "{}{}{}{}{}{}{}{:?}",
                s.dx_alert_on, s.dx_alert_new, s.dx_alert_band, s.dx_alert_unconf, s.dx_alert_iota, s.dx_alert_eqsl, s.dx_cluster_auto, s.dx_alert_bands
            );
            if after != before {
                s.save();
                *self.shared.settings.write().unwrap() = s;
            }
            if connect {
                self.cluster_connect(ctx);
            }
            self.dxal.win = open;
        }
        if let Some(s) = tune {
            self.tune_to_spot(&s);
        }
    }
}
