//! Fenêtre « Modes numériques » : FT8 et FT4 (liste des décodages, échange en cours, émission,
//! séquence automatique, notation au carnet).
use super::{draw_flag, dxcc, theme, App};
use crate::dig::{self, Log};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::time::Duration;

#[derive(Default)]
pub struct DigUi {
    pub open: bool,
    pub dx: String,
    pub dx_grid: String,
    /// report que nous donnons (SNR du correspondant)
    pub rpt: i32,
    /// report reçu
    pub rcvd: String,
    pub msgs: [String; 6],
    pub sel: usize,
    pub custom: String,
    pub auto_seq: bool,
    pub recq: bool,
    pub autolog: bool,
    pub band: usize,
    pub logged: bool,
    pub tx_count: u32,
    pub last_tx: String,
    pub filter_me: bool,
    pub seen_seq: u64,
}

impl App {
    fn dig_my(&self) -> (String, String) {
        let prof = self.active_profile().cloned().unwrap_or_default();
        let op = self.active_op().cloned();
        let call = op.as_ref().map(|o| o.station_callsign.clone()).filter(|c| !c.is_empty()).unwrap_or(prof.station_callsign.clone());
        let grid = op.as_ref().map(|o| o.my_gridsquare.clone()).filter(|c| !c.is_empty()).unwrap_or(prof.my_gridsquare.clone());
        (call.trim().to_uppercase(), grid.trim().to_uppercase())
    }

    fn dig_refresh_msgs(&mut self) {
        let (my, grid) = self.dig_my();
        let dx = if self.dig.dx.is_empty() { "DX".to_string() } else { self.dig.dx.clone() };
        self.dig.msgs = dig::standard_msgs(&dx, &my, &grid, self.dig.rpt, false);
    }

    fn dig_set_tx(&mut self, idx: usize, enable: bool) {
        self.dig.sel = idx;
        self.dig_refresh_msgs();
        let msg = self.dig.msgs[idx].clone();
        if let Some(e) = &self.dig_engine {
            let mut g = e.st.lock().unwrap();
            g.tx_msg = msg;
            if enable {
                g.tx_enabled = true;
            }
        }
    }

    fn dig_log_qso(&mut self) {
        if self.dig.logged || self.dig.dx.is_empty() {
            return;
        }
        let ft4 = self.dig_engine.as_ref().map(|e| e.st.lock().unwrap().ft4).unwrap_or(false);
        let freq = self.shared.status.lock().unwrap().rig.as_ref().map(|r| r.freq);
        let f = &mut self.form;
        if f.editing {
            f.next();
        }
        f.q.call = self.dig.dx.clone();
        f.q.gridsquare = self.dig.dx_grid.clone();
        f.q.mode = if ft4 { "FT4" } else { "FT8" }.into();
        f.q.rst_sent = format!("{:+03}", self.dig.rpt);
        f.q.rst_rcvd = self.dig.rcvd.clone();
        if let Some(fr) = freq {
            f.freq = format!("{fr:.6}");
            f.q.band = crate::bands::band_for(fr).unwrap_or("").to_string();
        }
        self.dig.logged = true;
        self.save_form();
        if let Some(e) = &self.dig_engine {
            e.st.lock().unwrap().log.push(Log::Info(format!("QSO avec {} noté au carnet", self.dig.dx)));
        }
    }

    /// Traite les nouveaux décodages : échange en cours et séquence automatique
    fn dig_process(&mut self) {
        let Some(e) = &self.dig_engine else { return };
        let (fresh, txlog, seq, enabled, tx_odd) = {
            let mut g = e.st.lock().unwrap();
            let f = std::mem::take(&mut g.fresh);
            let last_tx = g.log.iter().rev().find_map(|l| if let Log::Tx(t) = l { Some(t.clone()) } else { None });
            (f, last_tx, g.tx_seq, g.tx_enabled, g.tx_odd)
        };
        let (my, _) = self.dig_my();
        let my_base = my.split('/').next().unwrap_or(&my).to_string();
        // une nouvelle émission vient de partir
        if let (Some(t), true) = (txlog, seq != self.dig.seen_seq) {
            self.dig.seen_seq = seq;
            if t == self.dig.last_tx {
                self.dig.tx_count += 1;
            } else {
                self.dig.tx_count = 1;
                self.dig.last_tx = t.clone();
            }
            // RR73 ou 73 émis : on relance le CQ ou on s'arrête
            if t.ends_with(" RR73") || t.ends_with(" 73") {
                if self.dig.recq {
                    self.dig.dx.clear();
                    self.dig.dx_grid.clear();
                    self.dig.logged = false;
                    self.dig_set_tx(5, false);
                } else if let Some(e) = &self.dig_engine {
                    e.st.lock().unwrap().tx_enabled = false;
                }
            }
        }
        for l in fresh {
            let (to, from, rest) = dig::parts(&l.d.text);
            if !from.is_empty() {
                crate::ft8::remember(&from);
            }
            let to_me = to == my || to == my_base;
            // pendant un échange, ce qui vient de notre propre créneau d'émission est ignoré
            if !to_me || (enabled && l.odd == tx_odd) {
                continue;
            }
            if let Some(e) = &self.dig_engine {
                e.st.lock().unwrap().log.push(Log::Rx(format!("{} {:+} {}", l.utc, l.d.snr, l.d.text)));
            }
            // quelqu'un répond à notre CQ : il devient le correspondant
            if self.dig.dx.is_empty() || (self.dig.dx != from && self.dig.sel == 5) || (!enabled && self.dig.dx != from) {
                self.dig.dx = from.clone();
                self.dig.dx_grid.clear();
                self.dig.rcvd.clear();
                self.dig.logged = false;
            }
            if from != self.dig.dx {
                continue;
            }
            self.dig.rpt = l.d.snr;
            if dig::is_grid(rest.trim()) {
                self.dig.dx_grid = rest.trim().to_string();
            }
            if let Some(r) = dig::report_of(rest.trim()) {
                self.dig.rcvd = format!("{r:+03}");
            }
            self.dig_refresh_msgs();
            if self.dig.auto_seq {
                let (next, done) = dig::next_step(&rest);
                if done && self.dig.autolog {
                    self.dig_log_qso();
                }
                match next {
                    Some(i) => {
                        // on répond sur le créneau opposé à celui du correspondant
                        if !enabled {
                            if let Some(e) = &self.dig_engine {
                                e.st.lock().unwrap().tx_odd = !l.odd;
                            }
                        }
                        // l'émission n'est jamais activée ici : seulement si l'opérateur l'a déjà activée
                        self.dig_set_tx(i, false);
                    }
                    None => {
                        if self.dig.recq {
                            self.dig.dx.clear();
                            self.dig.logged = false;
                            self.dig_set_tx(5, false);
                        } else if let Some(e) = &self.dig_engine {
                            e.st.lock().unwrap().tx_enabled = false;
                        }
                    }
                }
            }
        }
        // garde-fou : le même message plus de 8 fois sans réponse
        if self.dig.tx_count >= 6 && self.dig.sel != 5 {
            if let Some(e) = &self.dig_engine {
                e.st.lock().unwrap().tx_enabled = false;
            }
            self.dig.tx_count = 0;
            self.toast("FT8 : pas de réponse après 6 envois, émission arrêtée");
        }
    }

    /// Répondre à une ligne (double-clic) : le correspondant devient l'émetteur de la ligne
    fn dig_answer(&mut self, l: &dig::Line) {
        let (to, from, rest) = dig::parts(&l.d.text);
        let (my, _) = self.dig_my();
        if from.is_empty() || from == my {
            return;
        }
        self.dig.dx = from.clone();
        self.dig.dx_grid = if dig::is_grid(rest.trim()) { rest.trim().to_string() } else { String::new() };
        self.dig.rpt = l.d.snr;
        self.dig.rcvd.clear();
        self.dig.logged = false;
        self.dig.tx_count = 0;
        if let Some(e) = &self.dig_engine {
            let mut g = e.st.lock().unwrap();
            g.tx_odd = !l.odd;
        }
        let my_base = my.split('/').next().unwrap_or(&my).to_string();
        let idx = if to == my || to == my_base { dig::next_step(&rest).0.unwrap_or(1) } else { 0 };
        self.dig_set_tx(idx, true);
        self.form.q.call = from;
        self.form.q.gridsquare = self.dig.dx_grid.clone();
        self.form.focus_call = false;
    }

    pub(crate) fn dig_window(&mut self, ctx: &egui::Context) {
        if !self.dig.open {
            if self.dig_engine.is_some() {
                self.dig_engine = None;
            }
            return;
        }
        let s = self.shared.settings();
        if self.dig_engine.is_none() {
            let e = dig::Engine::start(self.shared.clone(), s.dig_ft4);
            {
                let mut g = e.st.lock().unwrap();
                g.out_device = s.dig_out.clone();
                g.level = s.dig_level;
                g.tx_freq = s.dig_tx_hz;
            }
            self.dig_engine = Some(e);
            self.dig.auto_seq = true;
            self.dig.autolog = true;
            if self.dig.rpt == 0 {
                self.dig.rpt = -10;
            }
            self.dig_refresh_msgs();
        }
        self.dig_process();
        ctx.request_repaint_after(Duration::from_millis(250));
        let flags = (self.flags.id(), self.flags.size_vec2());
        let (my, mygrid) = self.dig_my();
        let my_base = my.split('/').next().unwrap_or(&my).to_string();
        let worked: std::collections::HashSet<String> = self.qsos.iter().map(|q| q.call.clone()).collect();
        let engine = self.dig_engine.as_ref().unwrap();
        let st = engine.st.clone();
        let mut open = true;
        let mut answer: Option<dig::Line> = None;
        let mut settings_changed: Option<crate::settings::Settings> = None;
        let mut halt = false;
        let mut cq = false;
        let mut enable = false;
        let mut goto: Option<f64> = None;
        egui::Window::new(crate::i18n::tr("📶 Modes numériques — FT8 / FT4")).open(&mut open).default_size([860.0, 640.0]).resizable(true).show(ctx, |ui| {
            ui.set_min_width(820.0);
            ui.set_max_width(ui.available_width().min(1100.0));
            let mut g = st.lock().unwrap();
            let ft4 = g.ft4;
            // ligne du haut : mode, bande, horloge des créneaux
            ui.horizontal(|ui| {
                let mut m4 = ft4;
                egui::ComboBox::from_id_salt("dmode").width(60.0).selected_text(crate::i18n::tr(if m4 { "FT4" } else { "FT8" })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut m4, false, crate::i18n::tr("FT8"));
                    ui.selectable_value(&mut m4, true, crate::i18n::tr("FT4"));
                });
                if m4 != ft4 {
                    g.ft4 = m4;
                    g.tx_enabled = false;
                    let mut ns = s.clone();
                    ns.dig_ft4 = m4;
                    settings_changed = Some(ns);
                    self.dig.band = 0;
                }
                let table = if g.ft4 { dig::FT4_FREQS } else { dig::FT8_FREQS };
                if self.dig.band >= table.len() {
                    self.dig.band = 0;
                }
                let (b, f) = table[self.dig.band];
                egui::ComboBox::from_id_salt("dband").width(130.0).selected_text(crate::i18n::tr(format!("{b}  {:.1} kHz", f * 1000.0))).show_ui(ui, |ui| {
                    for (i, (b, f)) in table.iter().enumerate() {
                        ui.selectable_value(&mut self.dig.band, i, crate::i18n::tr(format!("{b}  {:.1} kHz", f * 1000.0)));
                    }
                });
                if ui.button(crate::i18n::tr("Aller")).on_hover_text(crate::i18n::tr("Place le poste sur cette fréquence en USB données")).clicked() {
                    goto = Some(table[self.dig.band].1);
                }
                let t = dig::now_secs();
                let (start, n) = dig::slot_of(t, g.ft4);
                let frac = ((t - start) / dig::period(g.ft4)) as f32;
                let utc = chrono::Utc::now().format("%H:%M:%S").to_string();
                let par = if n % 2 == 0 { "1er créneau" } else { "2e créneau" };
                let txt = if g.transmitting { format!("{utc} UTC · {par} · ÉMISSION") } else { format!("{utc} UTC · {par}") };
                ui.label(RichText::new(crate::i18n::tr(txt)).color(if g.transmitting { theme::RED() } else { theme::AMBER() }));
                ui.add(egui::ProgressBar::new(frac).desired_width(180.0).desired_height(8.0).fill(if g.transmitting { theme::RED() } else { theme::AMBER() }));
            });
            // décodages
            let lines: Vec<dig::Line> = if self.dig.filter_me {
                g.lines.iter().filter(|l| l.d.text.contains(&my_base) || (!self.dig.dx.is_empty() && l.d.text.contains(&self.dig.dx))).cloned().collect()
            } else {
                g.lines.iter().rev().take(400).rev().cloned().collect()
            };
            let h = (ui.available_height() - 250.0).max(180.0);
            ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                ui.set_min_height(h);
                ui.style_mut().interaction.selectable_labels = false;
                TableBuilder::new(ui)
                    .striped(true)
                    .stick_to_bottom(true)
                    .max_scroll_height(h)
                    .min_scrolled_height(h)
                    .sense(egui::Sense::click())
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(62.0))
                    .column(Column::exact(34.0))
                    .column(Column::exact(34.0))
                    .column(Column::exact(44.0))
                    .column(Column::remainder().at_least(220.0))
                    .column(Column::initial(170.0).clip(true))
                    .column(Column::initial(70.0).clip(true))
                    .header(20.0, |mut hd| {
                        for t in ["UTC", "dB", "DT", "Hz", "Message", "Pays", "Distance"] {
                            hd.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(t)).strong());
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(20.0, lines.len(), |mut row| {
                            let l = &lines[row.index()];
                            let (to, from, rest) = dig::parts(&l.d.text);
                            let to_me = to == my || to == my_base;
                            let col = if to_me {
                                theme::RED()
                            } else if !self.dig.dx.is_empty() && from == self.dig.dx {
                                theme::AMBER()
                            } else if to == "CQ" {
                                if worked.contains(&from) { theme::MUTED() } else { theme::GREEN() }
                            } else {
                                theme::TEXT()
                            };
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("{}:{}:{}", &l.utc[0..2], &l.utc[2..4], &l.utc[4..6]))).monospace().size(12.0));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("{:+}", l.d.snr))).monospace().size(12.0));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("{:.1}", (l.d.dt * 10.0).round() / 10.0 + 0.0))).monospace().size(12.0));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("{:.0}", l.d.freq))).monospace().size(12.0));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(&l.d.text)).monospace().color(col));
                            });
                            row.col(|ui| {
                                if let Some(e) = dxcc::lookup(&from) {
                                    draw_flag(ui, flags, e.flag, 12.0);
                                    ui.label(RichText::new(crate::i18n::tr(&e.name)).size(12.0).color(theme::MUTED()));
                                }
                            });
                            row.col(|ui| {
                                if dig::is_grid(rest.trim()) {
                                    if let Some(km) = dig::distance_km(&mygrid, rest.trim()) {
                                        ui.label(RichText::new(crate::i18n::tr(format!("{km:.0} km"))).size(12.0).color(theme::MUTED()));
                                    }
                                }
                            });
                            let r = row.response();
                            if r.double_clicked() {
                                answer = Some(l.clone());
                            }
                        });
                    });
            });
            // échanges
            egui::Frame::new().fill(theme::PANEL()).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_min_height(70.0);
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().id_salt("dlog").max_height(70.0).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    if g.log.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("Vos échanges (émis et reçus) s'affichent ici. Double-clic sur une ligne : répondre à cette station.")).color(theme::MUTED()));
                    }
                    let n = g.log.len();
                    for l in &g.log[n.saturating_sub(60)..] {
                        match l {
                            Log::Rx(t) => ui.label(RichText::new(crate::i18n::tr(format!("◀ {t}"))).monospace().color(theme::TEXT())),
                            Log::Tx(t) => ui.label(RichText::new(crate::i18n::tr(format!("▶ {t}"))).monospace().color(theme::RED())),
                            Log::Info(t) => ui.label(RichText::new(crate::i18n::tr(t)).small().color(theme::MUTED())),
                        };
                    }
                });
            });
            // correspondant et émission
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Corresp."));
                let r1 = ui.add(egui::TextEdit::singleline(&mut self.dig.dx).desired_width(100.0));
                ui.label(crate::i18n::tr("Loc."));
                ui.add(egui::TextEdit::singleline(&mut self.dig.dx_grid).desired_width(60.0));
                ui.label(crate::i18n::tr("Report"));
                let r2 = ui.add(egui::DragValue::new(&mut self.dig.rpt).range(-30..=30));
                if r1.changed() || r2.changed() {
                    self.dig.dx = self.dig.dx.to_uppercase();
                    self.dig_refresh_msgs();
                }
                ui.label(crate::i18n::tr("TX"));
                let mut f = g.tx_freq;
                if ui.add(egui::DragValue::new(&mut f).range(200.0..=3000.0).speed(5.0).suffix(" Hz")).changed() {
                    g.tx_freq = f;
                    let mut ns = s.clone();
                    ns.dig_tx_hz = f;
                    settings_changed = Some(ns);
                }
                ui.radio_value(&mut g.tx_odd, false, crate::i18n::tr("1er créneau"));
                ui.radio_value(&mut g.tx_odd, true, crate::i18n::tr("2e créneau"));
            });
            ui.horizontal(|ui| {
                let cur = g.tx_msg.clone();
                egui::ComboBox::from_id_salt("dmsg").width(260.0).selected_text(crate::i18n::tr(if cur.is_empty() { "message à émettre" } else { &cur })).show_ui(ui, |ui| {
                    for (i, m) in self.dig.msgs.clone().iter().enumerate() {
                        if ui.selectable_label(cur == *m, crate::i18n::tr(format!("Tx{}  {m}", i + 1))).clicked() {
                            self.dig.sel = i;
                            g.tx_msg = m.clone();
                        }
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.dig.custom).hint_text(crate::i18n::tr("message libre (13 caractères)")).desired_width(170.0));
                        if ui.button(crate::i18n::tr("Utiliser")).clicked() && !self.dig.custom.trim().is_empty() {
                            g.tx_msg = self.dig.custom.trim().to_uppercase();
                        }
                    });
                });
                if ui.add(if g.tx_enabled { egui::Button::new(RichText::new(crate::i18n::tr("● Émission activée")).color(egui::Color32::WHITE)).fill(theme::RED()) } else { egui::Button::new(crate::i18n::tr("Activer l'émission")) }).on_hover_text(crate::i18n::tr("Émet le message choisi à chaque créneau choisi")).clicked() {
                    enable = true;
                }
                if ui.button(crate::i18n::tr("Appeler CQ")).clicked() {
                    cq = true;
                }
                if ui.button(crate::i18n::tr("Stop")).clicked() {
                    halt = true;
                }
                ui.checkbox(&mut self.dig.auto_seq, crate::i18n::tr("Séquence auto"));
                ui.checkbox(&mut self.dig.recq, crate::i18n::tr("Relancer CQ"));
                ui.checkbox(&mut self.dig.autolog, crate::i18n::tr("Noter au carnet"));
            });
            ui.horizontal(|ui| {
                let status = if g.decoding { "décodage…".to_string() } else { g.last_decode.clone() };
                ui.label(RichText::new(crate::i18n::tr(status)).small().color(theme::MUTED()));
                ui.checkbox(&mut self.dig.filter_me, crate::i18n::tr("Seulement mes échanges"));
                if !g.msg.is_empty() {
                    ui.colored_label(theme::AMBER(), crate::i18n::tr(g.msg.clone()));
                }
                if my.is_empty() {
                    ui.colored_label(theme::RED(), crate::i18n::tr("Renseignez votre indicatif dans le profil de station"));
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Sortie audio"));
                let devs = self.dig_outs.clone();
                let mut dev = g.out_device.clone();
                egui::ComboBox::from_id_salt("dout").width(300.0).selected_text(crate::i18n::tr(if dev.is_empty() { "sortie par défaut" } else { &dev })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut dev, String::new(), crate::i18n::tr("sortie par défaut"));
                    for d in &devs {
                        ui.selectable_value(&mut dev, d.clone(), crate::i18n::tr(d));
                    }
                });
                if dev != g.out_device {
                    g.out_device = dev.clone();
                    let mut ns = settings_changed.clone().unwrap_or(s.clone());
                    ns.dig_out = dev;
                    settings_changed = Some(ns);
                }
                ui.label(crate::i18n::tr("Niveau"));
                let mut lv = g.level;
                if ui.add(egui::Slider::new(&mut lv, 0.0..=1.0).show_value(false)).changed() {
                    g.level = lv;
                    let mut ns = settings_changed.clone().unwrap_or(s.clone());
                    ns.dig_level = lv;
                    settings_changed = Some(ns);
                }
                let audio_ok = g.rx_end > 0.0 && dig::now_secs() - g.rx_end < 2.0;
                ui.label(RichText::new(crate::i18n::tr(if g.transmitting { "émission" } else if audio_ok { "réception active" } else { "pas d'audio (Paramètres › Waterfall)" })).color(if g.transmitting {
                    theme::RED()
                } else if audio_ok {
                    theme::GREEN()
                } else {
                    theme::AMBER()
                }));
            });
        });
        if let Some(ns) = settings_changed {
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        }
        if let Some(f) = goto {
            self.shared.rig_cmd(crate::cat::RigCmd::Freq(f));
            self.shared.rig_cmd(crate::cat::RigCmd::Mode("PKTUSB".into()));
        }
        if let Some(l) = answer {
            self.dig_answer(&l);
        }
        if cq {
            self.dig.dx.clear();
            self.dig.dx_grid.clear();
            self.dig.logged = false;
            self.dig.tx_count = 0;
            self.dig_set_tx(5, true);
        }
        if enable {
            if let Some(e) = &self.dig_engine {
                let mut g = e.st.lock().unwrap();
                if g.tx_msg.is_empty() {
                    g.tx_msg = self.dig.msgs.get(self.dig.sel).cloned().unwrap_or_default();
                }
                g.tx_enabled = !g.tx_enabled;
            }
        }
        if halt {
            if let Some(e) = &self.dig_engine {
                e.halt_tx();
            }
        }
        if !open {
            self.dig.open = false;
            self.dig_engine = None;
        }
    }
}
