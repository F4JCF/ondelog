//! Mode terrain : écran épuré pour le portable (POTA, SOTA, WWFF…). Noir sur blanc et gros caractères pour lire
//! en plein soleil, gros boutons, et tout se fait au clavier : Entrée enregistre, Échap efface, Tab passe au champ
//! suivant, F2 change de mode, F3 / F4 changent de bande, F11 quitte le mode terrain.
use eframe::egui::{self, Key, RichText};

use crate::{bands, cat, dxcc, lookup, refs, theme};

/// Bandes proposées sur l'écran terrain (les plus utilisées en portable)
const BANDS: &[&str] = &["80m", "60m", "40m", "30m", "20m", "17m", "15m", "12m", "10m", "6m", "2m", "70cm"];
/// Modes proposés : (texte du bouton, mode ADIF)
const MODES: &[&str] = &["SSB", "CW", "FM", "FT8"];

impl super::App {
    /// Entre ou sort du mode terrain (menu Affichage ou F11)
    pub(crate) fn set_terrain(&mut self, ctx: &egui::Context, on: bool) {
        let mut s = self.shared.settings();
        s.terrain = on;
        s.save();
        *self.shared.settings.write().unwrap() = s;
        theme::set_sun(on);
        theme::apply_visuals(ctx);
        self.form.focus_call = true;
    }

    /// Mode suivant (F2) : envoie le mode au poste, ou change seulement la saisie si le poste n'est pas relié
    fn terrain_mode(&mut self, m: &str) {
        let rig = self.shared.status.lock().unwrap().rig.clone();
        match rig {
            Some(r) => {
                let rm = match m {
                    "SSB" => {
                        if r.freq < 10.0 {
                            "LSB"
                        } else {
                            "USB"
                        }
                    }
                    "FT8" => "PKTUSB",
                    x => x,
                };
                self.shared.rig_cmd(cat::RigCmd::Mode(rm.to_string()));
                if m == "FT8" {
                    self.form.q.mode = "FT8".into();
                }
            }
            None => {
                self.form.q.mode = m.to_string();
                self.form.q.rst_sent = bands::default_rst(m).into();
                self.form.q.rst_rcvd = bands::default_rst(m).into();
            }
        }
    }

    fn terrain_band(&mut self, b: &str) {
        let rig = self.shared.status.lock().unwrap().rig.clone();
        match rig {
            Some(r) => self.qsy_band(b, &r),
            None => self.form.q.band = b.to_string(),
        }
    }

    /// Écran du mode terrain, à la place du panneau de saisie et de la liste
    pub(crate) fn terrain_panel(
        &mut self,
        ctx: &egui::Context,
        lookup_res: &Option<Result<lookup::Info, String>>,
        pending: bool,
        dupe_of: &Option<String>,
    ) {
        // raccourcis clavier
        let (f2, f3, f4) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::F2),
                i.consume_key(egui::Modifiers::NONE, Key::F3),
                i.consume_key(egui::Modifiers::NONE, Key::F4),
            )
        });
        let cur_mode = mode_group(&self.form.q.mode);
        if f2 {
            let i = MODES.iter().position(|m| *m == cur_mode).map(|i| (i + 1) % MODES.len()).unwrap_or(0);
            self.terrain_mode(MODES[i]);
        }
        if f3 || f4 {
            let i = BANDS.iter().position(|b| *b == self.form.q.band);
            let n = match (i, f4) {
                (Some(i), true) => (i + 1).min(BANDS.len() - 1),
                (Some(i), false) => i.saturating_sub(1),
                (None, _) => 4,
            };
            if self.qo100 {
                self.qo100_set(false);
            }
            self.terrain_band(BANDS[n]);
        }

        let op = self.active_op().cloned();
        let count = op.as_ref().map(|o| self.op_count(&o.uuid)).unwrap_or(0);
        let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let today_n = self.qsos.iter().filter(|q| !q.deleted && q.start.starts_with(&today)).count();
        let mut last: Vec<crate::db::Qso> = self
            .qsos
            .iter()
            .filter(|q| !q.deleted && op.as_ref().map(|o| super::ex(q, "APP_ONDELOG_OP") == o.uuid).unwrap_or(true))
            .cloned()
            .collect();
        last.sort_by(|a, b| b.start.cmp(&a.start));
        last.truncate(6);
        let flags = (self.flags.id(), self.flags.size_vec2());
        let op_prog = op
            .as_ref()
            .map(|o| o.program.clone())
            .filter(|p| refs::program(p).is_some_and(|x| x.threshold > 0))
            .unwrap_or_else(|| "POTA".into());
        let rig = self.shared.status.lock().unwrap().rig.clone();

        let mut save = false;
        let mut clear = false;
        let mut quit = false;
        let mut band_click: Option<&str> = None;
        let mut mode_click: Option<&str> = None;
        let mut qo_click = false;

        egui::TopBottomPanel::top("terrain_top")
            .frame(egui::Frame::default().fill(theme::PANEL()).inner_margin(egui::Margin::symmetric(14, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(chrono::Utc::now().format("%H:%M").to_string()).monospace().size(44.0).strong());
                    ui.label(RichText::new("UTC").size(18.0).color(theme::MUTED()));
                    ui.add_space(20.0);
                    match &rig {
                        Some(r) => {
                            let hz = (r.freq * 1e6).round() as u64;
                            ui.label(
                                RichText::new(format!("{}.{:03}.{:02}", hz / 1_000_000, hz / 1000 % 1000, hz % 1000 / 10))
                                    .monospace()
                                    .size(44.0)
                                    .strong()
                                    .color(theme::CYAN()),
                            );
                            ui.label(RichText::new(crate::i18n::tr(&r.mode)).size(26.0).strong());
                        }
                        None => {
                            ui.label(RichText::new(crate::i18n::tr("Poste non connecté")).size(22.0).color(theme::MUTED()));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(crate::i18n::tr("Quitter le mode terrain (F11)")).clicked() {
                            quit = true;
                        }
                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            self.battery_widgets(ui, true);
                            let fix = self.shared.status.lock().unwrap().gps.clone();
                            if let Some(f) = fix {
                                ui.label(RichText::new(format!("📍 {}", f.grid())).monospace().size(22.0))
                                    .on_hover_text(crate::i18n::tr("Locator donné par le GPS"));
                            }
                            if !crate::netstate::online() {
                                let t = self.outbox_status().map(|x| x.0).unwrap_or_default();
                                ui.label(RichText::new("📶 ✗").size(22.0).color(theme::ORANGE()).strong()).on_hover_text(crate::i18n::tr(t));
                            }
                            if let Some((t, warn)) = self.usb_status() {
                                let r = RichText::new(if warn { "💾 ✗" } else { "💾 ✓" }).size(22.0);
                                ui.label(if warn { r.color(theme::RED()).strong() } else { r }).on_hover_text(crate::i18n::tr(t));
                            }
                        });
                    });
                });
                // activation en cours et compteur
                ui.horizontal_wrapped(|ui| {
                    match &op {
                        Some(o) => {
                            let thr = refs::program(&o.program).map(|p| p.threshold).unwrap_or(0) as usize;
                            let title = if o.title.is_empty() { o.refs.clone() } else { o.title.clone() };
                            ui.label(RichText::new(format!("{} — {}", title, o.station_callsign.to_uppercase())).size(22.0).strong());
                            let (txt, col) = if thr == 0 {
                                (crate::i18n::tr(format!("{count} QSO")), theme::TEXT())
                            } else if count >= thr {
                                (crate::i18n::tr(format!("{count} QSO — activation validée ✔")), theme::GREEN())
                            } else {
                                (crate::i18n::tr(format!("{count} QSO — encore {} pour valider", thr - count)), theme::ORANGE())
                            };
                            ui.label(RichText::new(txt).size(22.0).strong().color(col));
                        }
                        None => {
                            ui.label(RichText::new(crate::i18n::tr(format!("Trafic courant · {today_n} QSO aujourd'hui"))).size(20.0));
                        }
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(theme::BG()).inner_margin(egui::Margin::symmetric(14, 10)))
            .show(ctx, |ui| {
                // bandes et modes : gros boutons
                ui.horizontal_wrapped(|ui| {
                    for b in BANDS {
                        let on = self.form.q.band == *b;
                        if ui.add(egui::Button::new(RichText::new(*b).strong()).selected(on).min_size(egui::vec2(72.0, 46.0))).clicked() {
                            band_click = Some(b);
                        }
                    }
                    if ui.add(egui::Button::new(RichText::new(crate::qo100::NAME).strong()).selected(self.qo100).min_size(egui::vec2(92.0, 46.0))).clicked() {
                        qo_click = true;
                    }
                });
                ui.horizontal(|ui| {
                    for m in MODES {
                        let on = cur_mode == *m;
                        if ui.add(egui::Button::new(RichText::new(*m).strong()).selected(on).min_size(egui::vec2(96.0, 46.0))).clicked() {
                            mode_click = Some(m);
                        }
                    }
                    ui.label(RichText::new(crate::i18n::tr("F2 mode · F3 / F4 bande")).size(16.0).color(theme::MUTED()));
                });
                if self.qo100 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::tr("Fréquence (MHz)")).size(20.0));
                        ui.add(egui::TextEdit::singleline(&mut self.form.freq).font(egui::FontId::monospace(24.0)).desired_width(170.0));
                        self.qo100_info(ui, 18.0);
                    });
                }
                ui.add_space(8.0);
                ui.separator();

                let f = &mut self.form;
                // indicatif : très gros, toujours prêt à la frappe
                let call = ui.add(
                    egui::TextEdit::singleline(&mut f.q.call)
                        .hint_text(crate::i18n::tr("Indicatif"))
                        .font(egui::FontId::monospace(46.0))
                        .desired_width(f32::INFINITY),
                );
                if f.focus_call || ctx.memory(|m| m.focused().is_none()) {
                    call.request_focus();
                    f.focus_call = false;
                }
                if call.changed() {
                    f.q.call = crate::quick::upper_call(&f.q.call);
                }
                if call.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    save = true;
                }
                call.on_hover_text(crate::i18n::tr(crate::QUICK_HELP));
                if crate::quick::is_line(&f.q.call) {
                    let q = crate::quick::parse(&f.q.call);
                    ui.label(RichText::new(crate::i18n::tr(format!("Entrée notera : {}", crate::quick::summary(&q)))).size(18.0).color(theme::CYAN()));
                }
                if let Some(d) = dupe_of {
                    ui.label(RichText::new(crate::i18n::tr(format!("DOUBLON : déjà contacté dans ce concours ({d})"))).size(24.0).strong().color(theme::RED()));
                }
                // doublon simple sur l'activation : même indicatif, même bande, même mode
                let cc = crate::quick::first_word(&f.q.call);
                if dupe_of.is_none() && cc.len() >= 3 {
                    if let Some(q) = last_same(&self.qsos, op.as_ref().map(|o| o.uuid.as_str()), &cc, &f.q.band, &f.q.mode) {
                        ui.label(
                            RichText::new(crate::i18n::tr(format!("Déjà dans le log : {} UTC, {} {}", q.start.get(11..16).unwrap_or(""), q.band, q.mode)))
                                .size(22.0)
                                .strong()
                                .color(theme::ORANGE()),
                        );
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if let Some(e) = dxcc::lookup(&crate::quick::first_word(&f.q.call)) {
                        super::draw_flag(ui, flags, e.flag, 26.0);
                        ui.label(RichText::new(crate::i18n::tr(&e.name)).size(24.0).strong());
                    }
                    // nom et QTH de la station contactée (QRZ.com, HamQTH, QRZCQ) ; le nom remplit aussi le champ Nom
                    match lookup_res {
                        Some(Ok(i)) => {
                            let name = i.full_name();
                            if !name.is_empty() {
                                ui.label(RichText::new("·").size(24.0).color(theme::MUTED()));
                                ui.label(RichText::new(name).size(28.0).strong().color(theme::ACCENT()));
                            }
                            let place = [i.qth.as_str(), i.grid.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("  ·  ");
                            if !place.is_empty() {
                                ui.label(RichText::new(place).size(20.0).color(theme::MUTED()));
                            }
                        }
                        Some(Err(e)) if e.starts_with("aucun service") => {
                            ui.label(RichText::new(crate::i18n::tr("Recherche du nom : aucun identifiant QRZ.com, HamQTH ou QRZCQ sur ce PC (Paramètres › Recherche ; chaque PC a ses propres réglages)")).size(16.0).color(theme::ORANGE()));
                        }
                        Some(Err(e)) => {
                            ui.label(RichText::new(crate::i18n::tr(format!("Recherche : {e}"))).size(16.0).color(theme::MUTED()));
                        }
                        _ if pending && f.q.call.trim().len() >= 3 => {
                            ui.spinner();
                            ui.label(RichText::new(crate::i18n::tr("Recherche de l'indicatif…")).size(16.0).color(theme::MUTED()));
                        }
                        _ => {}
                    }
                });
                ui.add_space(6.0);
                egui::Grid::new("terrain_form").num_columns(4).spacing([14.0, 10.0]).show(ui, |ui| {
                    let mut enter = |r: egui::Response, ui: &mut egui::Ui| {
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            save = true;
                        }
                    };
                    let big = egui::FontId::monospace(30.0);
                    ui.label(RichText::new(crate::i18n::tr("RST envoyé")).size(20.0));
                    let r = ui.add_sized([120.0, 46.0], egui::TextEdit::singleline(&mut f.q.rst_sent).font(big.clone()));
                    enter(r, ui);
                    ui.label(RichText::new(crate::i18n::tr("RST reçu")).size(20.0));
                    let r = ui.add_sized([120.0, 46.0], egui::TextEdit::singleline(&mut f.q.rst_rcvd).font(big.clone()));
                    enter(r, ui);
                    ui.end_row();
                    ui.label(RichText::new(crate::i18n::tr("Sa référence")).size(20.0));
                    let r = ui.add_sized(
                        [260.0, 40.0],
                        egui::TextEdit::singleline(&mut f.p2p_ref)
                            .hint_text(crate::i18n::tr("parc, sommet…"))
                            .font(egui::FontId::monospace(24.0)),
                    );
                    if r.changed() {
                        f.p2p_ref = f.p2p_ref.to_uppercase();
                        // programme de la référence : celui de l'activation en cours, POTA par défaut
                        if f.p2p_prog.is_empty() {
                            f.p2p_prog = op_prog.clone();
                        }
                    }
                    enter(r, ui);
                    ui.label(RichText::new(crate::i18n::tr("Nom")).size(20.0));
                    let r = ui.add_sized([260.0, 40.0], egui::TextEdit::singleline(&mut f.q.name).font(egui::FontId::proportional(24.0)));
                    enter(r, ui);
                    ui.end_row();
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let b = egui::Button::new(RichText::new(crate::i18n::tr("ENREGISTRER  ⏎")).size(28.0).strong().color(egui::Color32::WHITE))
                        .fill(theme::ORANGE())
                        .min_size(egui::vec2(300.0, 64.0));
                    if ui.add(b).clicked() {
                        save = true;
                    }
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Effacer (Échap)")).size(24.0)).min_size(egui::vec2(200.0, 64.0))).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        clear = true;
                    }
                });
                ui.add_space(10.0);
                theme::section(ui, "Derniers QSO");
                egui::Grid::new("terrain_last").striped(true).num_columns(5).spacing([22.0, 6.0]).show(ui, |ui| {
                    for q in &last {
                        ui.label(RichText::new(q.start.get(11..16).unwrap_or("")).monospace().size(22.0));
                        ui.label(RichText::new(&q.call).monospace().size(24.0).strong());
                        ui.label(RichText::new(&q.band).size(20.0));
                        ui.label(RichText::new(&q.mode).size(20.0));
                        ui.label(RichText::new(format!("{} / {}", q.rst_sent, q.rst_rcvd)).size(20.0).color(theme::MUTED()));
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(crate::i18n::tr("Clavier : Entrée enregistre · Échap efface · Tab champ suivant · F2 mode · F3 / F4 bande · F11 quitte"))
                        .size(15.0)
                        .color(theme::MUTED()),
                );
            });

        if qo_click {
            let on = !self.qo100;
            self.qo100_set(on);
        }
        if let Some(b) = band_click {
            if self.qo100 {
                self.qo100_set(false);
            }
            self.terrain_band(b);
        }
        if let Some(m) = mode_click {
            self.terrain_mode(m);
        }
        if save {
            self.save_form();
            self.form.focus_call = true;
        }
        if clear {
            self.form.next();
            self.form.focus_call = true;
        }
        if quit {
            self.set_terrain(ctx, false);
        }
    }
}

/// Famille de mode pour les boutons (USB/LSB -> SSB, FT4 compté avec FT8)
fn mode_group(m: &str) -> &'static str {
    match m {
        "SSB" | "USB" | "LSB" => "SSB",
        "CW" => "CW",
        "FM" => "FM",
        "FT8" | "FT4" | "MFSK" => "FT8",
        _ => "",
    }
}

/// Dernier QSO de l'activation (ou du log) avec cet indicatif sur la même bande et le même mode
fn last_same<'a>(qsos: &'a [crate::db::Qso], op: Option<&str>, call: &str, band: &str, mode: &str) -> Option<&'a crate::db::Qso> {
    qsos.iter()
        .filter(|q| !q.deleted && q.call == call && q.band == band && mode_group(&q.mode) == mode_group(mode))
        .filter(|q| op.map(|o| super::ex(q, "APP_ONDELOG_OP") == o).unwrap_or(true))
        .max_by(|a, b| a.start.cmp(&b.start))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn familles_de_modes() {
        assert_eq!(mode_group("USB"), "SSB");
        assert_eq!(mode_group("FT4"), "FT8");
        assert_eq!(mode_group("RTTY"), "");
    }
}
