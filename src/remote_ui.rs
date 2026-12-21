//! Fenêtre « Accès à distance » : ce PC sert de station (relié au poste) ou pilote une station distante.
use super::{theme, App};
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct RemoteUi {
    pub open: bool,
    ins: Vec<String>,
    outs: Vec<String>,
    addrs: Vec<String>,
    /// contrôle du poste avant le passage en « station distante » (pour y revenir)
    before: Option<String>,
}

fn dev_combo(ui: &mut egui::Ui, id: &str, val: &mut String, off: Option<&mut bool>, devs: &[String], none_label: &str) {
    let off_now = off.as_ref().map(|o| **o).unwrap_or(false);
    // sans case « off » (sortie vers le poste) : chaîne vide = pas d'audio, pas de « Par défaut »
    let has_default = off.is_some();
    let cur = if off_now || (!has_default && val.is_empty()) {
        none_label.to_string()
    } else if val.is_empty() {
        "Par défaut".to_string()
    } else {
        val.clone()
    };
    let mut choice: Option<(bool, String)> = None;
    egui::ComboBox::from_id_salt(id).width(300.0).selected_text(crate::i18n::tr(cur)).show_ui(ui, |ui| {
        if ui.selectable_label(off_now || (!has_default && val.is_empty()), crate::i18n::tr(none_label)).clicked() {
            choice = Some((true, val.clone()));
        }
        if has_default && ui.selectable_label(!off_now && val.is_empty(), crate::i18n::tr("Par défaut")).clicked() {
            choice = Some((false, String::new()));
        }
        for d in devs {
            if ui.selectable_label(!off_now && val == d, crate::i18n::tr(d)).clicked() {
                choice = Some((false, d.clone()));
            }
        }
    });
    if let Some((o, v)) = choice {
        *val = v;
        if let Some(off) = off {
            *off = o;
        } else if o {
            val.clear();
        }
    }
}

impl App {
    pub(crate) fn remote_window(&mut self, ctx: &egui::Context) {
        if !self.remote_ui.open {
            return;
        }
        if self.remote_ui.ins.is_empty() && self.remote_ui.outs.is_empty() {
            self.remote_ui.ins = crate::audio::input_devices();
            self.remote_ui.outs = crate::txaudio::output_devices();
            self.remote_ui.addrs = if_addrs::get_if_addrs()
                .map(|v| v.into_iter().filter(|i| !i.is_loopback() && i.ip().is_ipv4()).map(|i| i.ip().to_string()).collect())
                .unwrap_or_default();
        }
        let s = self.shared.settings();
        let mut ns = s.clone();
        let st = {
            let g = self.remote_srv.st.lock().unwrap();
            (g.clients.clone(), g.listening, g.msg.clone(), g.log.clone())
        };
        let rig_msg = self.shared.status(|x| x.rig_msg.clone());
        let mut open = true;
        let (ins, outs) = (self.remote_ui.ins.clone(), self.remote_ui.outs.clone());
        egui::Window::new(crate::i18n::tr("🌐 Accès à distance")).open(&mut open).default_width(620.0).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            theme::section(ui, "Ce PC est relié au poste (station)");
            egui::Grid::new("remsrv").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Port TCP"));
                ui.add(egui::DragValue::new(&mut ns.remote_srv_port).range(1024..=65535));
                ui.end_row();
                ui.label(crate::i18n::tr("Mot de passe"));
                ui.add(egui::TextEdit::singleline(&mut ns.remote_srv_pass).password(true).hint_text(crate::i18n::tr("6 caractères au moins")).desired_width(220.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Audio venant du poste"));
                ui.checkbox(&mut ns.remote_rx_audio, crate::i18n::tr("Envoyer l'audio reçu (entrée choisie pour le waterfall)"));
                ui.end_row();
                ui.label(crate::i18n::tr("Audio vers le poste"));
                dev_combo(ui, "remrout", &mut ns.remote_rout, None, &outs, "Pas d'audio (phonie impossible)");
                ui.end_row();
            });
            ui.checkbox(&mut ns.remote_srv_on, RichText::new(crate::i18n::tr("Autoriser l'accès à distance")).strong());
            if ns.remote_srv_on && ns.remote_rx_audio && !ns.wf_enabled {
                ui.colored_label(theme::ORANGE(), crate::i18n::tr("Activez le waterfall (Paramètres › Audio) sur l'entrée audio du poste : c'est cet audio qui est envoyé."));
            }
            match st.1 {
                Some(p) => {
                    let who = if st.0.is_empty() { "aucun opérateur connecté".to_string() } else { format!("connecté : {}", st.0.join(", ")) };
                    ui.label(RichText::new(crate::i18n::tr(format!("En service sur le port {p} — {who}"))).color(theme::GREEN()));
                    if !self.remote_ui.addrs.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(format!("Adresse(s) de ce PC sur le réseau local : {}", self.remote_ui.addrs.join(", ")))).color(theme::MUTED()));
                    }
                }
                None if !st.2.is_empty() => {
                    ui.colored_label(theme::ORANGE(), crate::i18n::tr(&st.2));
                }
                None => {
                    ui.label(RichText::new(crate::i18n::tr("Arrêté")).color(theme::MUTED()));
                }
            }
            if !st.3.is_empty() {
                egui::CollapsingHeader::new(crate::i18n::tr("Journal")).id_salt("remlog").show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(110.0).stick_to_bottom(true).show(ui, |ui| {
                        for l in &st.3 {
                            ui.label(RichText::new(crate::i18n::tr(l)).small().monospace());
                        }
                    });
                });
            }
            ui.label(RichText::new(crate::i18n::tr("Le PTT est coupé si l'opérateur distant se déconnecte, ou si son audio s'arrête plus de 3 secondes pendant l'émission. Pare-feu : autorisez OndeLog (Windows) ou ouvrez le port (Linux : sudo ufw allow 4540).")).small().color(theme::MUTED()));
            ui.add_space(8.0);

            theme::section(ui, "Ce PC pilote une station distante");
            egui::Grid::new("remcli").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Station"));
                ui.add(egui::TextEdit::singleline(&mut ns.remote_host).hint_text(crate::i18n::tr("adresse ou adresse:4540 (IP, nom, adresse VPN)")).desired_width(300.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Mot de passe"));
                ui.add(egui::TextEdit::singleline(&mut ns.remote_pass).password(true).desired_width(220.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Micro de ce PC"));
                dev_combo(ui, "remmic", &mut ns.remote_mic, Some(&mut ns.remote_mic_off), &ins, "Pas de micro");
                ui.end_row();
                ui.label(crate::i18n::tr("Haut-parleurs de ce PC"));
                dev_combo(ui, "remspk", &mut ns.remote_spk, Some(&mut ns.remote_spk_off), &outs, "Pas de son");
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ns.rig_backend == "remote" {
                    if ui.button(crate::i18n::tr("Se déconnecter de la station")).clicked() {
                        ns.rig_backend = self.remote_ui.before.take().unwrap_or("none".into());
                    }
                    ui.label(RichText::new(crate::i18n::tr(&rig_msg)).color(if rig_msg.starts_with("Poste connecté") { theme::GREEN() } else { theme::ORANGE() }));
                } else if ui.add_enabled(!ns.remote_host.trim().is_empty(), egui::Button::new(RichText::new(crate::i18n::tr("Se connecter à la station")).color(egui::Color32::WHITE)).fill(theme::ACCENT())).clicked() {
                    self.remote_ui.before = Some(ns.rig_backend.clone());
                    ns.rig_backend = "remote".into();
                }
            });
            ui.label(RichText::new(crate::i18n::tr("Une fois connecté, OndeLog pilote le poste de la station comme s'il était branché ici : fréquence, mode, PTT, CW, satellites. Pour passer par Internet, utilisez de préférence un VPN (WireGuard, Tailscale) plutôt qu'une redirection de port : les échanges ne sont pas chiffrés, seul le mot de passe est protégé.")).small().color(theme::MUTED()));
        });
        if ns != s {
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        }
        if !open {
            self.remote_ui.open = false;
        }
    }
}
