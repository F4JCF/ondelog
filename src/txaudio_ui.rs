//! Fenêtre « Audio d'émission » : gain micro, processeur, égaliseur, moniteur, VOX et puissance, réglés par le CAT.
use super::{theme, App};
use crate::cat::{Proto, RigCmd, TxParam};
use eframe::egui::{self, RichText};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct TxAudioUi {
    pub open: bool,
    asked: bool,
    vals: BTreeMap<TxParam, i32>,
    /// curseurs déplacés, envoyés au poste une fois le bouton de la souris relâché
    pending: BTreeMap<TxParam, i32>,
}

fn label(p: TxParam, pct_power: bool) -> &'static str {
    match p {
        TxParam::Power if pct_power => "Puissance (%)",
        TxParam::Power => "Puissance (W)",
        TxParam::Mic => "Gain micro",
        TxParam::Proc => "Processeur (compresseur)",
        TxParam::ProcLvl => "Niveau du processeur",
        TxParam::MicEq => "Égaliseur micro",
        TxParam::Mon => "Écoute de l'émission (moniteur)",
        TxParam::MonLvl => "Niveau de l'écoute",
        TxParam::Vox => "VOX",
        TxParam::VoxGain => "Gain du VOX",
    }
}

impl App {
    pub(crate) fn txaudio_window(&mut self, ctx: &egui::Context) {
        if !self.txa.open {
            self.txa.asked = false;
            return;
        }
        let rig_on = self.shared.status(|s| s.rig.is_some());
        if rig_on && !self.txa.asked {
            self.txa.asked = true;
            self.shared.status(|s| {
                s.tx_audio = None;
                s.tx_msg = "Lecture des réglages du poste…".into();
            });
            self.shared.rig_cmd(RigCmd::TxGet);
        }
        let (read, msg) = self.shared.status(|s| (s.tx_audio.take(), s.tx_msg.clone()));
        if let Some(m) = read {
            self.txa.vals = m;
        }
        let s = self.shared.settings();
        // Icom et rigctld : puissance en % ; Yaesu, Kenwood, Elecraft : en watts
        let proto = (s.rig_backend == "cat").then(|| crate::cat::model(&s.cat_model).proto);
        let pct_power = !matches!(proto, Some(Proto::YaesuNew | Proto::Kenwood | Proto::Elecraft));
        let mut send: Vec<(TxParam, i32)> = vec![];
        let mut reread = false;
        let mut open = true;
        egui::Window::new(crate::i18n::tr("🎤 Audio d'émission")).open(&mut open).default_width(460.0).resizable(false).show(ctx, |ui| {
            if !rig_on {
                ui.colored_label(theme::ORANGE(), crate::i18n::tr("Poste non connecté (Paramètres › Poste)."));
            }
            if !msg.is_empty() {
                ui.label(RichText::new(crate::i18n::tr(&msg)).color(theme::MUTED()));
            }
            egui::Grid::new("txa").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                for p in TxParam::ALL {
                    let Some(v) = self.txa.vals.get(&p).copied() else { continue };
                    ui.label(crate::i18n::tr(label(p, pct_power)));
                    if p.is_switch() {
                        let mut on = v != 0;
                        let txt = if on { "en marche" } else { "arrêt" };
                        if ui.checkbox(&mut on, crate::i18n::tr(txt)).changed() {
                            send.push((p, on as i32));
                            self.txa.vals.insert(p, on as i32);
                        }
                    } else {
                        let mut x = v;
                        let lo = if p == TxParam::Power && !pct_power { 5 } else { 0 };
                        let r = ui.add(egui::Slider::new(&mut x, lo..=100).trailing_fill(true));
                        if r.changed() {
                            self.txa.vals.insert(p, x);
                            self.txa.pending.insert(p, x);
                        }
                    }
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(rig_on, egui::Button::new(crate::i18n::tr("⟳ Relire le poste"))).clicked() {
                    reread = true;
                }
            });
            ui.label(
                RichText::new(crate::i18n::tr("Les réglages fins de l'égaliseur (fréquence, niveau et largeur des 3 bandes) et des filtres d'émission se font dans les menus du poste. Kenwood et Elecraft : puissance et gain micro (et processeur, VOX sur Kenwood)."))
                    .small()
                    .color(theme::MUTED()),
            );
        });
        // curseurs : envoi quand la souris est relâchée (pas un ordre par pixel pendant le glissé)
        if !self.txa.pending.is_empty() && !ctx.input(|i| i.pointer.any_down()) {
            send.extend(std::mem::take(&mut self.txa.pending));
        }
        for (p, v) in send {
            self.shared.rig_cmd(RigCmd::TxSet(p, v));
        }
        if reread {
            self.txa.asked = false;
        }
        if !open {
            self.txa.open = false;
        }
    }
}
