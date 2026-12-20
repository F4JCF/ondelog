//! Affichage : mode nuit, mode compact et alertes de propagation.
use crate::{bands, solar, theme};
use eframe::egui::{self, RichText};
use std::time::Instant;

#[derive(Default)]
pub struct ViewState {
    /// taille de la fenêtre avant le passage en mode compact
    pub before_compact: Option<egui::Vec2>,
    /// alertes déjà signalées (clés) et journal (heure UTC, texte)
    pub seen: std::collections::HashSet<String>,
    pub log: Vec<(String, String)>,
    /// alertes nouvelles, affichées dans la fenêtre surgissante
    pub fresh: Vec<String>,
    pub prev: Option<solar::Solar>,
    pub last_updated: String,
    pub prop_win: bool,
    pub started: Option<Instant>,
}

impl super::App {
    /// Entrées du menu Affichage
    pub(crate) fn view_menu(&mut self, ui: &mut egui::Ui) {
        let mut s = self.shared.settings();
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Aspect :"));
            for (v, t) in [(true, "Graphite (façade de poste)"), (false, "Bleu nuit")] {
                if ui.radio(s.graphite == v, crate::i18n::tr(t)).clicked() && s.graphite != v {
                    s.graphite = v;
                    changed = true;
                    theme::set_graphite(v);
                    theme::apply_visuals(ui.ctx());
                }
            }
        });
        if ui.checkbox(&mut s.night, crate::i18n::tr("Mode nuit (rouge, préserve la vision nocturne)")).changed() {
            changed = true;
            theme::set_night(s.night);
            theme::apply_visuals(ui.ctx());
        }
        if ui.checkbox(&mut s.compact, crate::i18n::tr("Mode compact (fréquence et saisie seulement)")).changed() {
            changed = true;
            let ctx = ui.ctx().clone();
            if s.compact {
                self.vstate.before_compact = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(900.0, 640.0)));
            } else {
                let sz = self.vstate.before_compact.take().unwrap_or(egui::vec2(1400.0, 850.0));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(sz));
            }
        }
        ui.menu_button("🌍 Langue / Language", |ui| {
            for (code, name) in crate::i18n::LANGS {
                if ui.radio(s.lang == *code, *name).clicked() {
                    s.lang = code.to_string();
                    crate::i18n::set_lang(code);
                    changed = true;
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        let mut terrain = s.terrain;
        if ui.checkbox(&mut terrain, crate::i18n::tr("Mode terrain (portable, plein soleil, clavier seul)  F11")).changed() {
            ui.close_menu();
            self.set_terrain(ui.ctx(), terrain);
            s.terrain = terrain;
        }
        changed |= ui.checkbox(&mut s.prop_alerts, crate::i18n::tr("Alertes de propagation")).changed();
        if ui.button(crate::i18n::tr("Propagation et alertes…")).clicked() {
            ui.close_menu();
            self.vstate.prop_win = true;
        }
        if changed {
            s.save();
            *self.shared.settings.write().unwrap() = s;
        }
    }

    /// Vue compacte : grande fréquence, mode, et les derniers QSO
    pub(crate) fn compact_panel(&mut self, ctx: &egui::Context) {
        let rig = self.last_rig.clone();
        egui::CentralPanel::default().show(ctx, |ui| {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                match &rig {
                    Some((f, m)) => {
                        ui.horizontal(|ui| {
                            let mhz = (*f * 1e6).round() as u64;
                            ui.label(
                                RichText::new(crate::i18n::tr(format!("{}.{:03}.{:03}", mhz / 1_000_000, mhz / 1000 % 1000, mhz % 1000)))
                                    .monospace()
                                    .size(34.0)
                                    .color(theme::CYAN()),
                            );
                            ui.label(RichText::new(crate::i18n::tr(m)).strong().size(18.0));
                            if let Some(b) = bands::band_for(*f) {
                                ui.label(RichText::new(crate::i18n::tr(b)).size(18.0).color(theme::MUTED()));
                            }
                        });
                    }
                    None => {
                        ui.label(RichText::new(crate::i18n::tr("Poste non connecté")).color(theme::MUTED()));
                    }
                }
            });
            ui.add_space(6.0);
            theme::section(ui, "Derniers QSO");
            let mut list: Vec<&crate::db::Qso> = self.qsos.iter().filter(|q| !q.deleted).collect();
            list.sort_by(|a, b| b.start.cmp(&a.start));
            egui::Grid::new("compact_last").striped(true).num_columns(5).show(ui, |ui| {
                for q in list.into_iter().take(12) {
                    ui.label(RichText::new(crate::i18n::tr(q.start.get(5..16).unwrap_or(""))).monospace());
                    ui.label(RichText::new(crate::i18n::tr(&q.call)).strong());
                    ui.label(crate::i18n::tr(&q.band));
                    ui.label(crate::i18n::tr(&q.mode));
                    ui.label(RichText::new(crate::i18n::tr(&q.name)).color(theme::MUTED()));
                    ui.end_row();
                }
            });
        });
    }

    /// Surveille les données de propagation et signale les nouvelles alertes
    pub(crate) fn prop_check(&mut self, ctx: &egui::Context) {
        let started = *self.vstate.started.get_or_insert_with(Instant::now);
        let cfg = self.shared.settings();
        let sol = self.shared.status.lock().unwrap().solar.clone();
        let Some(sol) = sol else { return };
        if sol.updated == self.vstate.last_updated {
            return;
        }
        self.vstate.last_updated = sol.updated.clone();
        let grid = self.active_profile().map(|p| p.my_gridsquare.clone()).unwrap_or_default();
        let day = solar::is_day(&grid);
        let list = solar::alerts(&sol, self.vstate.prev.as_ref(), day);
        self.vstate.prev = Some(sol);
        let now = chrono::Utc::now().format("%H:%M").to_string();
        for (k, t) in list {
            if self.vstate.seen.insert(k) {
                self.vstate.log.push((now.clone(), t.clone()));
                // pas de fenêtre pour les données du cache lues au démarrage
                if cfg.prop_alerts && started.elapsed().as_secs() > 5 {
                    self.vstate.fresh.push(t);
                }
            }
        }
        ctx.request_repaint();
    }

    pub(crate) fn prop_windows(&mut self, ctx: &egui::Context) {
        if !self.vstate.fresh.is_empty() {
            let mut open = true;
            egui::Window::new(crate::i18n::tr("Alerte de propagation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 60.0))
                .show(ctx, |ui| {
                    for t in &self.vstate.fresh {
                        ui.label(RichText::new(crate::i18n::tr(format!("⚠ {t}"))).strong().color(theme::AMBER()));
                    }
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Détails…")).clicked() {
                            self.vstate.prop_win = true;
                            self.vstate.fresh.clear();
                        }
                        if ui.button(crate::i18n::tr("Fermer")).clicked() {
                            self.vstate.fresh.clear();
                        }
                    });
                });
            if !open {
                self.vstate.fresh.clear();
            }
        }
        if !self.vstate.prop_win {
            return;
        }
        let mut open = true;
        let (sol, msg) = {
            let st = self.shared.status.lock().unwrap();
            (st.solar.clone(), st.solar_msg.clone())
        };
        egui::Window::new(crate::i18n::tr("Propagation et alertes")).open(&mut open).default_width(460.0).show(ctx, |ui| {
            match &sol {
                Some(s) => {
                    ui.label(crate::i18n::tr(format!(
                        "Flux solaire {}  ·  A {}  ·  K {}  ·  taches {}  ·  rayons X {}",
                        s.sfi, s.a, s.k, s.sn, s.xray
                    )));
                    ui.label(RichText::new(crate::i18n::tr(format!("Champ magnétique : {}  ·  bruit : {}  ·  mis à jour : {}", s.geomag, s.noise, s.updated))).small().color(theme::MUTED()));
                    ui.add_space(4.0);
                    egui::Grid::new("prop_bands").striped(true).num_columns(3).show(ui, |ui| {
                        ui.strong(crate::i18n::tr("Bandes"));
                        ui.strong(crate::i18n::tr("Jour"));
                        ui.strong(crate::i18n::tr("Nuit"));
                        ui.end_row();
                        let col = |c: &str| match c {
                            "Good" => theme::GREEN(),
                            "Fair" => theme::AMBER(),
                            _ => theme::RED(),
                        };
                        for g in solar::BAND_GROUPS {
                            ui.label(crate::i18n::tr(g));
                            for t in ["day", "night"] {
                                let c = s.bands.get(&(g.to_string(), t.to_string())).cloned().unwrap_or_default();
                                ui.colored_label(col(&c), crate::i18n::tr(solar::fr_cond(&c)));
                            }
                            ui.end_row();
                        }
                    });
                    if !s.vhf.is_empty() {
                        ui.add_space(4.0);
                        theme::section(ui, "VHF");
                        for ((n, l), v) in &s.vhf {
                            ui.label(RichText::new(crate::i18n::tr(format!("{n} ({l}) : {v}"))).small());
                        }
                    }
                }
                None => {
                    ui.label(crate::i18n::tr(if msg.is_empty() { "Chargement des données de hamqsl.com…".to_string() } else { msg.clone() }));
                }
            }
            ui.separator();
            theme::section(ui, "Alertes de la session");
            if self.vstate.log.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("Aucune alerte pour l'instant. OndeLog signale le sporadique E en Europe (6 m, 4 m, 2 m), l'aurore, les orages magnétiques (K ≥ 5) et les bandes HF qui s'ouvrent.")).small().color(theme::MUTED()));
            }
            for (h, t) in self.vstate.log.iter().rev() {
                ui.label(crate::i18n::tr(format!("{h} UTC  {t}")));
            }
            ui.label(RichText::new(crate::i18n::tr("Données : hamqsl.com (N0NBH), relues toutes les 30 minutes.")).small().color(theme::MUTED()));
        });
        self.vstate.prop_win = open;
    }
}
