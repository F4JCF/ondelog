//! Fenêtre « VARA » : pilotage du modem VARA (programme à part), liaison clavier à clavier, QSO notés au carnet.
use super::{theme, App};
use crate::db::Qso;
use crate::vara::{self, Engine};
use eframe::egui::{self, text::LayoutJob, FontId, RichText, TextFormat};
use std::time::Duration;

#[derive(Default)]
pub struct VaraUi {
    pub open: bool,
    pub engine: Option<Engine>,
    /// réglages avec lesquels le moteur a été lancé (relancé s'ils changent)
    key: String,
    pub tx_text: String,
    /// correspondant de la dernière liaison (placé une seule fois dans la saisie)
    linked_for: String,
}

impl App {
    /// Note au carnet une liaison VARA terminée
    fn vara_log(&mut self, e: vara::Ended, variant: &str) {
        let rig = self.shared.status.lock().unwrap().rig.as_ref().map(|r| r.freq);
        let freq = rig.unwrap_or(0.0);
        let mut q = Qso {
            call: e.call.clone(),
            start: e.start.clone(),
            freq,
            band: crate::bands::band_for(freq).unwrap_or("").to_string(),
            mode: vara::submode(variant).into(),
            rst_sent: String::new(),
            rst_rcvd: e.sn.map(|v| format!("{:+03}", v.round() as i32)).unwrap_or_default(),
            ..Default::default()
        };
        // ce que la recherche d'indicatif a déjà trouvé dans la saisie
        let f = &self.form.q;
        if f.call.eq_ignore_ascii_case(&e.call) {
            q.name = f.name.clone();
            q.qth = f.qth.clone();
            q.gridsquare = f.gridsquare.clone();
            q.comment = f.comment.clone();
        }
        q.extra.insert("QSO_DATE_OFF".into(), chrono::Utc::now().format("%Y%m%d").to_string());
        q.extra.insert("TIME_OFF".into(), chrono::Utc::now().format("%H%M%S").to_string());
        self.log_external(q, "VARA");
    }

    pub(crate) fn vara_window(&mut self, ctx: &egui::Context) {
        if !self.vara.open {
            if let Some(e) = self.vara.engine.take() {
                // liaison encore ouverte à la fermeture : on la note quand même
                let pending: Vec<vara::Ended> = {
                    let mut g = e.st.lock().unwrap();
                    let mut v = std::mem::take(&mut g.ended);
                    if let Some((call, _, start)) = g.link.take() {
                        v.push(vara::Ended { call, start, sn: g.sn });
                    }
                    v
                };
                drop(e);
                if self.shared.settings().vara_autolog {
                    let variant = self.shared.settings().vara_variant;
                    for x in pending {
                        self.vara_log(x, &variant);
                    }
                }
            }
            return;
        }
        let s = self.shared.settings();
        let mycall = self.cw_ctx().mycall;
        let key = format!("{}|{}|{}|{}|{}|{}", s.vara_host, s.vara_port, s.vara_variant, s.vara_bw, s.vara_ptt_cat, mycall);
        if self.vara.engine.is_none() || self.vara.key != key {
            self.vara.engine = None;
            self.vara.key = key;
            self.vara.engine = Some(Engine::start(
                self.shared.clone(),
                vara::Config {
                    host: s.vara_host.clone(),
                    port: s.vara_port,
                    mycall: mycall.clone(),
                    variant: s.vara_variant.clone(),
                    bw: s.vara_bw,
                    ptt_cat: s.vara_ptt_cat,
                },
            ));
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let st = self.vara.engine.as_ref().unwrap().st.clone();
        // liaisons terminées -> carnet ; nouvelle liaison -> indicatif dans la saisie
        let (ended, link_call) = {
            let mut g = st.lock().unwrap();
            (std::mem::take(&mut g.ended), g.link.as_ref().map(|l| l.0.clone()))
        };
        if s.vara_autolog {
            for e in ended {
                self.vara_log(e, &s.vara_variant);
            }
        }
        if let Some(c) = &link_call {
            if *c != self.vara.linked_for {
                self.vara.linked_for = c.clone();
                if !self.form.editing {
                    self.form.q.call = c.clone();
                }
            }
        }
        let macros = if s.kbd_macros.is_empty() {
            crate::kbd_ui::DEFAULT_MACROS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>()
        } else {
            s.kbd_macros.clone()
        };
        let previews: Vec<String> = macros.iter().map(|(_, t)| self.kbd_expand(t)).collect();
        let mut open = true;
        let mut ns = s.clone();
        let mut send: Option<String> = None;
        let mut command: Option<String> = None;
        let mut call_to: Option<String> = None;
        let mut log_now = false;
        let mut set_call: Option<String> = None;
        egui::Window::new(crate::i18n::tr("📡 VARA")).open(&mut open).default_size([720.0, 600.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            ui.set_min_width(640.0);
            let g = st.lock().unwrap();
            // état
            ui.horizontal_wrapped(|ui| {
                let (txt, col) = if !g.tnc {
                    ("● VARA non connecté", theme::RED())
                } else if g.link.is_some() {
                    ("● liaison établie", theme::GREEN())
                } else {
                    ("● VARA prêt", theme::AMBER())
                };
                ui.label(RichText::new(crate::i18n::tr(txt)).color(col).strong());
                if !g.msg.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&g.msg)).color(theme::MUTED()));
                }
                if g.ptt {
                    ui.label(RichText::new(crate::i18n::tr("● émission")).color(theme::RED()).strong());
                }
                if g.busy {
                    ui.label(RichText::new(crate::i18n::tr("canal occupé")).color(theme::AMBER()));
                }
                if let Some(v) = g.sn {
                    ui.label(crate::i18n::tr(format!("S/B {} dB", format!("{v:.1}").replace('.', crate::i18n::comma()))));
                }
                if g.buffer > 0 {
                    ui.label(crate::i18n::tr(format!("{} octets à émettre", g.buffer)));
                }
                if !g.version.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&g.version)).small().color(theme::MUTED()));
                }
            });
            // réglages
            egui::CollapsingHeader::new(crate::i18n::tr("Réglages de la liaison avec VARA")).id_salt("vara_cfg").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Adresse"));
                    ui.add(egui::TextEdit::singleline(&mut ns.vara_host).desired_width(120.0));
                    ui.label(crate::i18n::tr("Port de commande"));
                    ui.add(egui::DragValue::new(&mut ns.vara_port).range(1..=65534));
                    ui.label(RichText::new(crate::i18n::tr(format!("(données : {})", ns.vara_port as u32 + 1))).color(theme::MUTED()));
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Programme"));
                    egui::ComboBox::from_id_salt("vara_var").selected_text(crate::i18n::tr(vara::submode(&ns.vara_variant))).show_ui(ui, |ui| {
                        for (k, v) in vara::VARIANTS {
                            ui.selectable_value(&mut ns.vara_variant, k.to_string(), crate::i18n::tr(*v));
                        }
                    });
                    if ns.vara_variant == "hf" {
                        ui.label(crate::i18n::tr("Largeur"));
                        egui::ComboBox::from_id_salt("vara_bw").selected_text(crate::i18n::tr(format!("{} Hz", ns.vara_bw))).show_ui(ui, |ui| {
                            for bw in [500u32, 2300, 2750] {
                                ui.selectable_value(&mut ns.vara_bw, bw, crate::i18n::tr(format!("{bw} Hz")));
                            }
                        });
                    }
                });
                ui.checkbox(&mut ns.vara_ptt_cat, crate::i18n::tr("OndeLog commande le PTT par le CAT (dans VARA, laissez le PTT sur « None » ou « VOX »)"));
                ui.checkbox(&mut ns.vara_autolog, crate::i18n::tr("Noter chaque liaison au carnet à sa fin"));
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "VARA (EA5HVK) est un programme à part, à installer et lancer : OndeLog le pilote par le réseau. Dans VARA, réglez la carte son du poste ; la version gratuite est limitée en vitesse.",
                    ))
                    .small()
                    .color(theme::MUTED()),
                );
            });
            // correspondant et commandes
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Correspondant"));
                ui.add(egui::TextEdit::singleline(&mut self.form.q.call).desired_width(100.0));
                let idle = g.tnc && g.link.is_none();
                if ui.add_enabled(idle && self.form.q.call.trim().len() >= 3, egui::Button::new(crate::i18n::tr("Appeler"))).clicked() {
                    call_to = Some(crate::quick::first_word(&self.form.q.call));
                }
                if ui.add_enabled(idle, egui::Button::new(crate::i18n::tr("CQ"))).on_hover_text(crate::i18n::tr("Envoie une trame d'appel général (CQ)")).clicked() {
                    command = Some(if s.vara_variant == "hf" { format!("CQFRAME {} {}", mycall, s.vara_bw) } else { format!("CQFRAME {mycall}") });
                }
                if ui.add_enabled(g.link.is_some() || g.pending, egui::Button::new(crate::i18n::tr("Fin de liaison"))).clicked() {
                    command = Some("DISCONNECT".into());
                }
                if ui.add_enabled(g.tnc, egui::Button::new(crate::i18n::tr("Abandon"))).on_hover_text(crate::i18n::tr("Coupe tout de suite (appel en cours ou liaison)")).clicked() {
                    command = Some("ABORT".into());
                }
                if ui.button(crate::i18n::tr("Noter au carnet")).clicked() {
                    log_now = true;
                }
            });
            if !g.heard.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("CQ entendus :")).color(theme::MUTED()));
                    for (c, t) in &g.heard {
                        if ui.small_button(format!("{c} {t}")).on_hover_text(crate::i18n::tr("Place cet indicatif dans la saisie")).clicked() {
                            set_call = Some(c.clone());
                        }
                    }
                });
            }
            // texte échangé
            let h = (ui.available_height() - 80.0).max(160.0);
            egui::Frame::new().fill(theme::CARD()).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_min_height(h);
                egui::ScrollArea::vertical().max_height(h).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = ui.available_width();
                    for (tx, t) in &g.text {
                        let color = if *tx { theme::RED() } else { theme::TEXT() };
                        job.append(t, 0.0, TextFormat { font_id: FontId::monospace(13.0), color, ..Default::default() });
                    }
                    if g.text.is_empty() {
                        job.append(
                            &crate::i18n::tr("Le texte échangé s'affiche ici. Appelez une station ou attendez qu'on vous appelle : VARA écoute en permanence."),
                            0.0,
                            TextFormat { font_id: FontId::proportional(13.0), color: theme::MUTED(), ..Default::default() },
                        );
                    }
                    ui.label(job);
                });
            });
            let linked = g.link.is_some();
            drop(g);
            ui.horizontal_wrapped(|ui| {
                for (i, (label, _)) in macros.iter().enumerate() {
                    let r = ui.add_enabled(linked, egui::Button::new(crate::i18n::tr(format!("F{} {label}", i + 1)))).on_hover_text(crate::i18n::tr(&previews[i]));
                    if r.clicked() {
                        send = Some(previews[i].clone());
                    }
                }
            });
            ui.horizontal(|ui| {
                let r = ui.add_enabled(
                    linked,
                    egui::TextEdit::singleline(&mut self.vara.tx_text).desired_width(ui.available_width() - 90.0).hint_text(crate::i18n::tr("Texte à envoyer puis Entrée")),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.vara.tx_text.trim().is_empty() {
                    send = Some(self.kbd_expand(self.vara.tx_text.trim()));
                    self.vara.tx_text.clear();
                    r.request_focus();
                }
                if ui.add_enabled(linked, egui::Button::new(crate::i18n::tr("Envoyer"))).clicked() && !self.vara.tx_text.trim().is_empty() {
                    send = Some(self.kbd_expand(self.vara.tx_text.trim()));
                    self.vara.tx_text.clear();
                }
            });
        });
        if !open {
            self.vara.open = false;
        }
        if ns != s {
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        }
        if let Some(c) = set_call {
            self.form.q.call = c;
            self.form.focus_call = false;
        }
        let Some(e) = &self.vara.engine else { return };
        if let Some(c) = command {
            e.command(&c);
        }
        if let Some(c) = call_to {
            e.connect(&mycall, &c);
        }
        let failed = send.map(|t| !e.send_text(&t)).unwrap_or(false);
        let log_info = if log_now {
            let call = crate::quick::first_word(&self.form.q.call);
            let g = e.st.lock().unwrap();
            let start = match &g.link {
                Some((c, _, st)) if *c == call => st.clone(),
                _ => chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            };
            Some((call, start, g.sn))
        } else {
            None
        };
        if failed {
            self.toast("VARA : envoi impossible (pas de liaison)");
        }
        if let Some((call, start, sn)) = log_info {
            if call.is_empty() {
                self.toast("Indiquez d'abord l'indicatif du correspondant");
            } else {
                let variant = s.vara_variant.clone();
                self.vara_log(vara::Ended { call, start, sn }, &variant);
            }
        }
    }
}
