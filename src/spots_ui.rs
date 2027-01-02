//! Fenêtre des spots : POTA, WWFF, SOTA, WWBOTA et DX cluster. Un clic accorde le poste et prépare la saisie.
use super::{bands, cat, draw_flag, dxcc, parse_freq_input, theme, App};
use crate::spots::{self, Spot};
use eframe::egui::{self, Align, Layout, RichText};
use egui_extras::{Column, TableBuilder};
use std::sync::atomic::Ordering;

impl App {
    pub(crate) fn spots_window(&mut self, ctx: &egui::Context) {
        self.spots.active.store(self.spots_win, Ordering::SeqCst);
        if !self.spots_win {
            return;
        }
        let mut open = true;
        let mut chosen: Option<Spot> = None;
        let rig = self.shared.status.lock().unwrap().rig.clone();
        let cur_band = rig
            .as_ref()
            .and_then(|r| bands::band_for(r.freq))
            .map(|s| s.to_string());
        let flags = (self.flags.id(), self.flags.size_vec2());
        // indicatifs déjà contactés : toutes bandes / bande en cours
        let (worked, worked_band): (
            std::collections::HashSet<String>,
            std::collections::HashSet<String>,
        ) = {
            let mut a = std::collections::HashSet::new();
            let mut b = std::collections::HashSet::new();
            for q in &self.qsos {
                a.insert(q.call.clone());
                if Some(q.band.as_str()) == cur_band.as_deref() {
                    b.insert(q.call.clone());
                }
            }
            (a, b)
        };
        // références déjà contactées, toutes bandes confondues
        let worked_refs: std::collections::HashSet<(String, String)> =
            self.qsos.iter().flat_map(|q| crate::refs::their_keys(&q.extra)).collect();
        egui::Window::new(crate::i18n::tr("📡 Spots"))
            .open(&mut open)
            .default_size([860.0, 460.0])
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.set_min_size(egui::vec2(820.0, 400.0));
                ui.horizontal(|ui| {
                    for (i, s) in spots::SOURCES.iter().enumerate() {
                        let n = self
                            .spots
                            .state
                            .lock()
                            .unwrap()
                            .lists
                            .get(s)
                            .map(|l| l.len())
                            .unwrap_or(0);
                        let label = if *s == "DX" {
                            format!("DX cluster ({n})")
                        } else {
                            format!("{s} ({n})")
                        };
                        ui.selectable_value(&mut self.spots_tab, i, crate::i18n::tr(label));
                    }
                });
                ui.separator();
                let src = spots::SOURCES[self.spots_tab.min(spots::SOURCES.len() - 1)];
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.spots_band_only, crate::i18n::tr("Bande en cours seulement"));
                    ui.label(crate::i18n::tr("Mode"));
                    egui::ComboBox::from_id_salt("spotmode")
                        .selected_text(crate::i18n::tr(self.spots_mode.as_str()))
                        .width(110.0)
                        .show_ui(ui, |ui| {
                            for m in ["Tous", "CW", "Phonie", "Numérique"] {
                                ui.selectable_value(&mut self.spots_mode, m.to_string(), crate::i18n::tr(m));
                            }
                        });
                    if src == "DX" {
                        ui.separator();
                        let mut s = self.shared.settings();
                        let before = s.dx_cluster.clone();
                        egui::ComboBox::from_id_salt("cluster")
                            .selected_text(crate::i18n::tr(&s.dx_cluster))
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for (h, d) in spots::CLUSTERS {
                                    ui.selectable_value(&mut s.dx_cluster, h.to_string(), crate::i18n::tr(*h))
                                        .on_hover_text(crate::i18n::tr(*d));
                                }
                            });
                        if s.dx_cluster != before {
                            s.save();
                            *self.shared.settings.write().unwrap() = s.clone();
                        }
                        if self.spots.cluster_running() {
                            if ui.button(crate::i18n::tr("Déconnecter")).clicked() {
                                self.spots.disconnect();
                            }
                        } else if ui.add(theme::primary("Connecter")).clicked() {
                            self.cluster_connect(ctx);
                        }
                        if ui.button(crate::i18n::tr("📢 Alertes…")).clicked() {
                            self.dxal.win = true;
                        }
                        if self.spots.cluster_running() {
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.spots_cmd)
                                    .hint_text(crate::i18n::tr("commande (sh/dx 30…)"))
                                    .desired_width(140.0),
                            );
                            if r.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                && !self.spots_cmd.trim().is_empty()
                            {
                                self.spots.send_cluster(self.spots_cmd.trim());
                                self.spots_cmd.clear();
                            }
                        }
                    } else if ui.button(crate::i18n::tr("⟳ Actualiser")).clicked() {
                        self.spots.refresh.store(true, Ordering::SeqCst);
                    }
                });
                let (list, msg) = {
                    let g = self.spots.state.lock().unwrap();
                    let msg = if src == "DX" {
                        g.cluster_msg.clone()
                    } else {
                        g.msg
                            .get(src)
                            .cloned()
                            .unwrap_or_else(|| "chargement…".into())
                    };
                    (g.lists.get(src).cloned().unwrap_or_default(), msg)
                };
                let mode_ok = |m: &str| match self.spots_mode.as_str() {
                    "CW" => m == "CW",
                    "Phonie" => matches!(m, "SSB" | "AM" | "FM"),
                    "Numérique" => matches!(
                        m,
                        "FT8" | "FT4" | "DATA" | "RTTY" | "PSK" | "PSK31" | "JS8" | "Q65" | "DIGI"
                    ),
                    _ => true,
                };
                let rows: Vec<Spot> = list
                    .into_iter()
                    .filter(|s| {
                        !self.spots_band_only
                            || bands::band_for(s.hz as f64 / 1e6).map(|b| b.to_string()) == cur_band
                    })
                    .filter(|s| mode_ok(&s.mode))
                    .collect();
                // ordre d'arrivée : le spot le plus récent en haut
                let mut rows = rows;
                let now_min = {
                    use chrono::Timelike;
                    let n = chrono::Utc::now();
                    (n.hour() * 60 + n.minute()) as i64
                };
                rows.sort_by_key(|s| crate::spots::age_min(&s.time, now_min));
                // entités et îles qui manquent (mêmes règles que les alertes DX)
                let rules = self.dx_rules();
                let badges: Vec<Option<crate::dxalert::Why>> =
                    rows.iter().map(|s| self.dxal.badge(s, &self.qsos, &rules)).collect();
                ui.label(
                    RichText::new(crate::i18n::tr(format!(
                        "{msg}  ·  {} affichés  ·  clic : accorder le poste et préparer la saisie",
                        rows.len()
                    )))
                    .small()
                    .color(theme::MUTED()),
                );
                if src == "DX" && self.spots.cluster_running() {
                    ui.horizontal(|ui| {
                        if self.spot_send.0.is_empty() && !self.form.q.call.is_empty() {
                            self.spot_send.0 = crate::quick::first_word(&self.form.q.call);
                        }
                        let khz = rig
                            .as_ref()
                            .map(|r| r.freq * 1000.0)
                            .or_else(|| parse_freq_input(&self.form.freq).map(|f| f * 1000.0));
                        ui.label(crate::i18n::tr("Signaler une station :"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.spot_send.0)
                                .hint_text(crate::i18n::tr("indicatif"))
                                .desired_width(90.0),
                        );
                        ui.label(
                            RichText::new(
                                crate::i18n::tr(khz.map(|k| format!("{k:.1} kHz"))
                                    .unwrap_or_else(|| "fréquence ?".into())),
                            )
                            .monospace()
                            .color(theme::CYAN()),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.spot_send.1)
                                .hint_text(crate::i18n::tr("commentaire (ex. 59 CQ, FT8 -05)"))
                                .desired_width(220.0),
                        );
                        let ok = khz.is_some() && !self.spot_send.0.trim().is_empty();
                        if ui
                            .add_enabled(ok, theme::primary("Envoyer le spot"))
                            .on_hover_text(
                                crate::i18n::tr("Envoie « DX fréquence indicatif commentaire » au cluster"),
                            )
                            .clicked()
                        {
                            let line = format!(
                                "DX {:.1} {} {}",
                                khz.unwrap_or(0.0),
                                self.spot_send.0.trim().to_uppercase(),
                                self.spot_send.1.trim()
                            );
                            self.spots.send_cluster(line.trim());
                            self.toast(format!("Spot envoyé : {}", line.trim()));
                            self.spot_send = Default::default();
                        }
                    });
                }
                let cur_hz = rig.as_ref().map(|r| (r.freq * 1e6).round() as u64);
                let with_ref = src != "DX";
                // les étiquettes sélectionnables captent le clic : on les rend inertes pour que la ligne reçoive le clic
                ui.style_mut().interaction.selectable_labels = false;
                TableBuilder::new(ui)
                    .min_scrolled_height(300.0)
                    .striped(true)
                    .resizable(true)
                    .sense(egui::Sense::click())
                    .cell_layout(Layout::left_to_right(Align::Center))
                    .column(Column::exact(46.0))
                    .column(Column::initial(120.0).at_least(80.0))
                    .column(Column::initial(80.0))
                    .column(Column::initial(50.0))
                    .column(Column::initial(if with_ref { 115.0 } else { 0.0 }).at_least(0.0))
                    .column(Column::remainder().at_least(120.0))
                    .column(Column::initial(80.0))
                    .header(22.0, |mut h| {
                        for t in [
                            "UTC",
                            "Indicatif",
                            "kHz",
                            "Mode",
                            if with_ref { "Réf." } else { "" },
                            if with_ref { "Nom" } else { "Commentaire" },
                            "Spotteur",
                        ] {
                            h.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(t)).strong());
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(22.0, rows.len(), |mut row| {
                            let s = &rows[row.index()];
                            let badge = badges[row.index()];
                            let here = cur_hz
                                .map(|f| (f as i64 - s.hz as i64).abs() < 1500)
                                .unwrap_or(false);
                            row.set_selected(here);
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(&s.time)).monospace());
                            });
                            row.col(|ui| {
                                if let Some(e) = dxcc::lookup(&s.call) {
                                    draw_flag(ui, flags, e.flag, 13.0);
                                }
                                let col = if worked_band.contains(&s.call) {
                                    theme::MUTED()
                                } else if worked.contains(&s.call) {
                                    theme::TEXT()
                                } else {
                                    theme::AMBER()
                                };
                                let r = ui.label(RichText::new(crate::i18n::tr(&s.call)).strong().color(col));
                                if let Some(w) = badge {
                                    ui.label(RichText::new(crate::i18n::tr(w.badge())).small().strong().color(w.color()))
                                        .on_hover_text(crate::i18n::tr(w.label()));
                                }
                                if worked_band.contains(&s.call) {
                                    ui.label(RichText::new("✓").color(theme::GREEN()));
                                    r.on_hover_text(crate::i18n::tr("Déjà contacté sur cette bande"));
                                } else if !worked.contains(&s.call) {
                                    r.on_hover_text(crate::i18n::tr("Jamais contacté"));
                                }
                            });
                            row.col(|ui| {
                                ui.label(
                                    RichText::new(crate::i18n::tr(format!("{:.1}", s.hz as f64 / 1000.0)))
                                        .monospace()
                                        .color(theme::CYAN()),
                                );
                            });
                            row.col(|ui| {
                                ui.label(crate::i18n::tr(&s.mode));
                            });
                            row.col(|ui| {
                                // un spot WWBOTA peut annoncer plusieurs références : une coche pour chacune
                                for rf in s.reference.split_whitespace() {
                                    if worked_refs.contains(&crate::refs::worked_key(s.source, rf)) {
                                        ui.label(RichText::new(rf).color(theme::MUTED()))
                                            .on_hover_text(crate::i18n::tr("Référence déjà contactée"));
                                        ui.label(RichText::new("✓").color(theme::GREEN()))
                                            .on_hover_text(crate::i18n::tr("Référence déjà contactée"));
                                    } else {
                                        ui.label(RichText::new(rf).color(theme::ORANGE()));
                                    }
                                }
                            });
                            row.col(|ui| {
                                let t = if with_ref { &s.info } else { &s.comment };
                                ui.label(crate::i18n::tr(t)).on_hover_text(crate::i18n::tr(if s.comment.is_empty() {
                                    s.info.as_str()
                                } else {
                                    s.comment.as_str()
                                }));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(&s.spotter)).color(theme::MUTED()));
                            });
                            if row.response().clicked() {
                                chosen = Some(s.clone());
                            }
                        });
                    });
            });
        self.spots_win = open;
        if let Some(s) = chosen {
            self.tune_to_spot(&s);
        }
    }

    /// Accorde le poste sur le spot et prépare la saisie (indicatif, mode, référence P2P)
    pub(crate) fn tune_to_spot(&mut self, s: &Spot) {
        let mhz = s.hz as f64 / 1e6;
        self.shared.rig_cmd(cat::RigCmd::Freq(mhz));
        if let Some(m) = spots::rig_mode_for(&s.mode, s.hz) {
            self.shared.rig_cmd(cat::RigCmd::Mode(m));
        }
        if self.form.editing {
            self.form.next();
        }
        let f = &mut self.form;
        f.q.call = s.call.clone();
        f.freq = format!("{mhz:.4}");
        f.q.band = bands::band_for(mhz).unwrap_or("").to_string();
        if let Some(m) = spots::log_mode_for(&s.mode) {
            if f.q.mode != m {
                f.q.mode = m.to_string();
                f.q.rst_sent = bands::default_rst(m).into();
                f.q.rst_rcvd = bands::default_rst(m).into();
            }
        }
        if s.source != "DX" && !s.reference.is_empty() {
            f.p2p_prog = s.source.to_string();
            f.p2p_ref = s
                .reference
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
        } else {
            f.p2p_prog.clear();
            f.p2p_ref.clear();
        }
        f.focus_call = true;
        // on a nous-mêmes fixé fréquence et mode : la prochaine lecture du poste ne doit pas écraser le mode choisi
        self.last_rig = Some((mhz, spots::rig_mode_for(&s.mode, s.hz).unwrap_or_default()));
    }
}
