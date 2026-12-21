//! Fenêtre « CW au clavier » : émission (keyer du poste ou ligne DTR/RTS), messages F1 à F5,
//! CQ automatique, et décodeur CW de l'audio reçu.
use super::{ex, theme, App};
use crate::cw::{self, Method};
use eframe::egui::{self, RichText};
use std::time::{Duration, Instant};

/// Décodage en cours
pub struct CwRx {
    pub rx: std::sync::mpsc::Receiver<(std::sync::Arc<Vec<f32>>, u32)>,
    pub dec: cw::Decoder,
    pub text: String,
    pub last_audio: Instant,
}

/// CQ automatique : message, nombre d'appels faits, prochain appel
pub struct CwCq {
    pub idx: usize,
    pub count: u32,
    pub next: Instant,
}

impl App {
    fn cw_method(&self) -> Method {
        let s = self.shared.settings();
        match s.cw_method.as_str() {
            "dtr" => Method::Line {
                port: s.cw_port.clone(),
                rts: false,
            },
            "rts" => Method::Line {
                port: s.cw_port.clone(),
                rts: true,
            },
            _ => Method::Cat,
        }
    }

    pub(crate) fn cw_ctx(&self) -> cw::MacroCtx {
        let prof = self.active_profile().cloned().unwrap_or_default();
        let op = self.active_op().cloned();
        let mycall = op
            .as_ref()
            .map(|o| o.station_callsign.clone())
            .filter(|c| !c.is_empty())
            .unwrap_or(prof.station_callsign.clone());
        let n = match &op {
            Some(o) => self
                .qsos
                .iter()
                .filter(|q| ex(q, "APP_ONDELOG_OP") == o.uuid)
                .count(),
            None => self.qsos.len(),
        } + 1;
        let opname = if prof.operator.is_empty() {
            mycall.split('/').next().unwrap_or("").to_string()
        } else {
            prof.operator.clone()
        };
        cw::MacroCtx {
            mycall,
            call: crate::quick::first_word(&self.form.q.call),
            nr: format!("{n:03}"),
            rst: if self.form.q.rst_sent.is_empty() {
                "599".into()
            } else {
                self.form.q.rst_sent.clone()
            },
            name: self.form.q.name.clone(),
            op: opname,
        }
    }

    /// Avant d'émettre : le poste en mode CW et le BK-IN allumé (sinon il ne fait que le bip local)
    pub(crate) fn cw_prepare_rig(&mut self) {
        let rig = self.shared.status.lock().unwrap().rig.clone();
        let Some(r) = rig else { return };
        if !r.mode.to_uppercase().starts_with("CW") {
            self.shared.rig_cmd(crate::cat::RigCmd::Mode("CW".into()));
        }
        self.shared.rig_cmd(crate::cat::RigCmd::BreakIn(true));
    }

    pub(crate) fn cw_send(&mut self, text: &str) {
        let t = cw::expand(text, &self.cw_ctx());
        let wpm = self.shared.settings().cw_wpm;
        let m = self.cw_method();
        self.cw_prepare_rig();
        if let Err(e) = self.keyer.send(self.shared.clone(), &t, wpm, m) {
            self.toast(format!("CW : {e}"));
        }
    }

    pub(crate) fn cw_window(&mut self, ctx: &egui::Context) {
        // CQ automatique : relance quand le keyer a fini et que l'écoute est écoulée
        if let Some(cq) = &mut self.cw_cq {
            let s = self.shared.settings();
            if self.keyer.busy() {
                cq.next = Instant::now() + Duration::from_secs(s.cw_cq_listen as u64);
            } else if Instant::now() >= cq.next {
                if cq.count >= s.cw_cq_max {
                    self.cw_cq = None;
                    self.toast("CQ auto terminé");
                } else {
                    cq.count += 1;
                    let m = s.cw_macros.get(cq.idx).cloned().unwrap_or_default();
                    cq.next = Instant::now() + Duration::from_secs(1);
                    self.cw_send(&m);
                }
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        // décodage
        if let Some(r) = &mut self.cw_rx {
            while let Ok((b, sr)) = r.rx.try_recv() {
                r.last_audio = Instant::now();
                let t = r.dec.feed(&b, sr);
                r.text.push_str(&t);
            }
            if r.text.len() > 6000 {
                let cut = r.text.len() - 5000;
                let cut = (cut..r.text.len())
                    .find(|i| r.text.is_char_boundary(*i))
                    .unwrap_or(0);
                r.text.drain(..cut);
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if !self.cw_win {
            if self.cw_rx.is_some() {
                self.cw_rx = None;
            }
            return;
        }
        let mut open = true;
        let mut s = self.shared.settings();
        let before = serde_json::to_string(&s).unwrap_or_default();
        let mut send: Option<String> = None;
        let mut stop = false;
        let mut set_call: Option<String> = None;
        let mut mem: Option<u8> = None;
        egui::Window::new(crate::i18n::tr("📻 CW au clavier")).open(&mut open).default_size([560.0, 640.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            egui::Grid::new("cwg").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Émission"));
                egui::ComboBox::from_id_salt("cwm")
                    .width(330.0)
                    .selected_text(crate::i18n::tr(match s.cw_method.as_str() {
                        "dtr" => "Ligne DTR d'un port série",
                        "rts" => "Ligne RTS d'un port série",
                        _ => "Keyer du poste (CAT)",
                    }))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut s.cw_method, "cat".into(), crate::i18n::tr("Keyer du poste (CAT)"));
                        ui.selectable_value(&mut s.cw_method, "dtr".into(), crate::i18n::tr("Ligne DTR d'un port série"));
                        ui.selectable_value(&mut s.cw_method, "rts".into(), crate::i18n::tr("Ligne RTS d'un port série"));
                    });
                ui.end_row();
                if s.cw_method != "cat" {
                    ui.label(crate::i18n::tr("Port"));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("cwp")
                            .width(240.0)
                            .selected_text(crate::i18n::tr(if s.cw_port.is_empty() { "choisir…" } else { &s.cw_port }))
                            .show_ui(ui, |ui| {
                                for p in &self.cw_ports {
                                    let label = if p.eq_ignore_ascii_case(s.cat_port.trim()) { format!("{p} (port du CAT)") } else { p.clone() };
                                    ui.selectable_value(&mut s.cw_port, p.clone(), crate::i18n::tr(label));
                                }
                            });
                        if ui.small_button("⟳").on_hover_text(crate::i18n::tr("Relire la liste des ports")).clicked() {
                            self.cw_ports = serialport::available_ports().map(|v| v.into_iter().map(|p| p.port_name).collect()).unwrap_or_default();
                        }
                    });
                    ui.end_row();
                }
                ui.label(crate::i18n::tr("Vitesse"));
                ui.add(egui::Slider::new(&mut s.cw_wpm, 8..=45).suffix(" mots/min"));
                ui.end_row();
                let c = self.cw_ctx();
                ui.label(crate::i18n::tr("Indicatif"));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr(&c.mycall)).strong().color(theme::CYAN()));
                    ui.label(crate::i18n::tr("  Correspondant"));
                    ui.add(egui::TextEdit::singleline(&mut self.form.q.call).hint_text(crate::i18n::tr("indicatif")).desired_width(120.0));
                });
                ui.end_row();
            });
            match s.cw_method.as_str() {
                "cat" => {
                    ui.label(
                        RichText::new(crate::i18n::tr("Icom, Kenwood, Elecraft, Yaesu (FT-991A, FTdx…) et rigctld. Le FT-817/857 n'a pas de keyer en CAT : prenez la ligne DTR ou RTS. Poste en mode CW et BK-IN allumé."))
                            .small()
                            .color(theme::MUTED()),
                    );
                }
                _ => {
                    let rts = s.cw_method == "rts";
                    let line = if rts { "RTS" } else { "DTR" };
                    let yaesu = s.rig_backend == "cat" && s.cat_model.starts_with("ft");
                    let same = s.rig_backend == "cat" && !s.cw_port.is_empty() && s.cw_port.trim().eq_ignore_ascii_case(s.cat_port.trim());
                    if yaesu {
                        if same {
                            ui.label(
                                RichText::new(crate::i18n::tr("⚠ Ce port est celui du CAT (« Enhanced »). Sur les Yaesu, la manipulation passe par l'AUTRE port USB du poste (« Standard ») : choisissez-le, ou passez en « Keyer du poste (CAT) »."))
                                    .strong()
                                    .color(theme::RED()),
                            );
                        }
                        ui.label(
                            RichText::new(crate::i18n::tr(format!("Yaesu : port USB « Standard » (pas celui du CAT), menu PC KEYING = {line} (FT-991A : menu 062), poste en mode CW et BK-IN allumé, sinon il ne fait que le bip local.")))
                                .small()
                                .color(theme::AMBER()),
                        );
                    } else {
                        ui.label(
                            RichText::new(crate::i18n::tr(format!("Réglez le menu du poste sur la ligne {line} (Icom : USB SEND/KEYING ; Kenwood : PC KEYING), mode CW et BK-IN (semi ou full break-in) allumé. Sur Icom, le port peut être celui du CAT.")))
                                .small()
                                .color(theme::MUTED()),
                        );
                    }
                    if ui
                        .button(crate::i18n::tr("Essai : clé baissée 2 s"))
                        .on_hover_text(crate::i18n::tr("Le poste doit passer en émission pendant 2 secondes (porteuse CW). Sinon, revoir le port, le menu du poste et le BK-IN."))
                        .clicked()
                    {
                        self.cw_prepare_rig();
                        if let Err(e) = self.keyer.test_line(self.shared.clone(), &s.cw_port, rts) {
                            self.toast(format!("CW : {e}"));
                        }
                    }
                }
            };
            ui.separator();
            let r = ui.add(egui::TextEdit::singleline(&mut self.cw_text).hint_text(crate::i18n::tr("Texte à émettre en CW, puis Entrée")).desired_width(f32::INFINITY));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.cw_text.trim().is_empty() {
                send = Some(std::mem::take(&mut self.cw_text));
                r.request_focus();
            }
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 8.0) / 2.0;
                if ui.add_sized([w, 26.0], theme::primary("Émettre")).clicked() && !self.cw_text.trim().is_empty() {
                    send = Some(std::mem::take(&mut self.cw_text));
                }
                if ui.add_sized([w, 26.0], egui::Button::new(crate::i18n::tr("Stop"))).clicked() {
                    stop = true;
                }
            });
            let sending = self.keyer.sending.lock().unwrap().clone();
            if !sending.is_empty() {
                ui.label(RichText::new(crate::i18n::tr(format!("▶ {sending}"))).monospace().color(theme::AMBER()));
            }
            ui.label(RichText::new(crate::i18n::tr("Messages programmables : {MYCALL} {CALL} {NR} {RST} {NAME} {OP}, prosignes <BT> <SK> <AR> <KN>")).small().color(theme::MUTED()));
            while s.cw_macros.len() < 5 {
                s.cw_macros.push(String::new());
            }
            for i in 0..5 {
                ui.horizontal(|ui| {
                    if ui.add_sized([34.0, 22.0], egui::Button::new(crate::i18n::tr(format!("F{}", i + 1)))).on_hover_text(crate::i18n::tr(cw::expand(&s.cw_macros[i], &self.cw_ctx()))).clicked() {
                        send = Some(s.cw_macros[i].clone());
                    }
                    ui.add(egui::TextEdit::singleline(&mut s.cw_macros[i]).desired_width(f32::INFINITY));
                });
            }
            let yaesu = s.rig_backend == "cat" && crate::cat::model(&s.cat_model).proto == crate::cat::Proto::YaesuNew;
            ui.add_enabled_ui(yaesu, |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Mémoires du keyer du poste"));
                    for n in 1..=5u8 {
                        if ui.button(crate::i18n::tr(format!("Mém. {n}"))).clicked() {
                            mem = Some(n);
                        }
                    }
                });
            })
            .response
            .on_disabled_hover_text(crate::i18n::tr("Lecture des mémoires du keyer : Yaesu récents (FT-991A, FT-891, FTdx…)"));
            ui.horizontal(|ui| {
                if let Some(cq) = &self.cw_cq {
                    if ui.add(theme::primary(&format!("Arrêter le CQ ({}/{})", cq.count, s.cw_cq_max))).clicked() {
                        self.cw_cq = None;
                        stop = true;
                    }
                } else if ui.button(crate::i18n::tr("CQ auto")).on_hover_text(crate::i18n::tr("Répète le message choisi, avec une écoute entre deux appels. Stop arrête.")).clicked() {
                    self.cw_cq = Some(CwCq { idx: s.cw_cq_macro, count: 0, next: Instant::now() });
                }
                egui::ComboBox::from_id_salt("cwcq").width(48.0).selected_text(crate::i18n::tr(format!("F{}", s.cw_cq_macro + 1))).show_ui(ui, |ui| {
                    for i in 0..5 {
                        ui.selectable_value(&mut s.cw_cq_macro, i, crate::i18n::tr(format!("F{}", i + 1)));
                    }
                });
                ui.label(crate::i18n::tr("écoute"));
                ui.add(egui::DragValue::new(&mut s.cw_cq_listen).range(2..=60).suffix(" s"));
                ui.label(crate::i18n::tr("au plus"));
                ui.add(egui::DragValue::new(&mut s.cw_cq_max).range(1..=200).suffix(" appels"));
            });
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("Réception : décodeur CW (audio du poste, le même que la chute d'eau)")).small().color(theme::MUTED()));
            let wf_on = s.wf_enabled;
            ui.horizontal(|ui| {
                if self.cw_rx.is_some() {
                    if ui.add(theme::primary("Décodage en cours")).clicked() {
                        self.cw_rx = None;
                    }
                } else if ui.add_enabled(wf_on, egui::Button::new(crate::i18n::tr("Décoder"))).on_disabled_hover_text(crate::i18n::tr("Activez l'entrée audio : Paramètres › Waterfall")).clicked() {
                    self.cw_rx = Some(CwRx { rx: crate::audio::subscribe(), dec: cw::Decoder::default(), text: String::new(), last_audio: Instant::now() });
                }
                if let Some(r) = &mut self.cw_rx {
                    ui.checkbox(&mut r.dec.auto, crate::i18n::tr("Note auto")).on_hover_text(crate::i18n::tr("Suit la note CW la plus forte ; sinon la tonalité ci-contre"));
                    if r.dec.auto {
                        ui.label(RichText::new(crate::i18n::tr(format!("{:.0} Hz", r.dec.freq))).monospace().color(theme::CYAN()));
                    } else {
                        ui.add(egui::DragValue::new(&mut r.dec.pitch).range(300.0..=1200.0).speed(5.0).suffix(" Hz"));
                    }
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(70.0, 10.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, theme::PANEL());
                    let mut lv = rect;
                    lv.set_width(rect.width() * r.dec.level.clamp(0.0, 1.0));
                    ui.painter().rect_filled(lv, 2.0, if r.dec.snr_db > 6.0 { theme::GREEN() } else { theme::MUTED() });
                    ui.label(RichText::new(crate::i18n::tr(format!("{} mots/min", r.dec.wpm()))).small());
                    if r.last_audio.elapsed() > Duration::from_secs(2) {
                        ui.colored_label(theme::AMBER(), crate::i18n::tr("pas d'audio"));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(crate::i18n::tr("Effacer")).clicked() {
                        if let Some(r) = &mut self.cw_rx {
                            r.text.clear();
                        }
                    }
                });
            });
            egui::Frame::new().fill(theme::PANEL()).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_min_height(ui.available_height().max(120.0));
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    let text = self.cw_rx.as_ref().map(|r| r.text.clone()).unwrap_or_default();
                    if text.trim().is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("Le texte reçu s'affiche ici. Double-clic sur un indicatif : il passe dans la saisie.")).color(theme::MUTED()));
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for w in text.split_whitespace() {
                            let call = cw::looks_like_call(w);
                            let rt = RichText::new(crate::i18n::tr(w)).monospace().size(15.0);
                            let r = ui.add(egui::Label::new(if call { rt.color(theme::AMBER()) } else { rt }).sense(egui::Sense::click()).selectable(false));
                            if call && r.double_clicked() {
                                set_call = Some(w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/').to_string());
                            }
                        }
                    });
                });
            });
        });
        // raccourcis : F1 à F5
        if open {
            let keys = [
                egui::Key::F1,
                egui::Key::F2,
                egui::Key::F3,
                egui::Key::F4,
                egui::Key::F5,
            ];
            for (i, k) in keys.iter().enumerate() {
                if ctx.input(|inp| inp.key_pressed(*k)) {
                    send = s.cw_macros.get(i).cloned();
                }
            }
        }
        if serde_json::to_string(&s).unwrap_or_default() != before {
            s.save();
            *self.shared.settings.write().unwrap() = s;
        }
        if stop {
            self.cw_cq = None;
            self.keyer.stop(&self.shared);
        }
        if let Some(t) = send {
            self.cw_cq = None;
            self.cw_send(&t);
        }
        if let Some(n) = mem {
            self.cw_prepare_rig();
            self.shared.rig_cmd(crate::cat::RigCmd::CwMem(n));
        }
        if let Some(c) = set_call {
            self.form.q.call = c.to_uppercase();
            self.form.focus_call = true;
            self.toast(format!("{} dans la saisie", self.form.q.call));
        }
        if !open {
            self.cw_win = false;
            self.cw_rx = None;
            self.cw_cq = None;
        }
    }
}
