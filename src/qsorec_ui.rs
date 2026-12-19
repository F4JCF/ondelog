//! Réglages et écoute des enregistrements audio des QSO.
use crate::db::Qso;
use crate::qsorec::{self, FIELD};
use crate::theme;
use eframe::egui::{self, RichText};
use std::sync::atomic::Ordering;

impl super::App {
    /// Appelé à chaque image : démarre le fil d'enregistrement et suit la saisie
    pub(crate) fn qrec_tick(&mut self) {
        let cfg = self.shared.settings();
        self.qrec.configure(&cfg);
        let active = cfg.rec_on && !self.form.editing && !self.form.q.call.trim().is_empty();
        self.qrec.set_active(active, cfg.rec_preroll);
    }

    /// Joint l'enregistrement au QSO qui va être noté (saisie à la main) ou venu d'un logiciel numérique
    pub(crate) fn qrec_attach(&mut self, q: &mut Qso, external: bool) {
        let cfg = self.shared.settings();
        if !cfg.rec_on {
            return;
        }
        let x = if external {
            if !cfg.rec_digital {
                return;
            }
            self.qrec.take(Some(cfg.rec_digital_secs))
        } else {
            self.qrec.take(None)
        };
        if let Some(x) = x {
            q.extra.insert(FIELD.into(), qsorec::save(q, x));
        }
    }

    /// Écoute (ou arrête) l'enregistrement d'un QSO sur les haut-parleurs du PC
    pub(crate) fn qrec_play(&mut self, q: &Qso) {
        if self.qrec.playing.lock().unwrap().as_deref() == Some(q.uuid.as_str()) {
            self.qrec.stop.store(true, Ordering::SeqCst);
            return;
        }
        if self.qrec.playing.lock().unwrap().is_some() {
            self.qrec.stop.store(true, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        let Some(rel) = q.extra.get(FIELD) else { return };
        let path = qsorec::path_of(rel);
        let data = match std::fs::read(&path) {
            Ok(d) => d,
            Err(_) => {
                self.toast(format!("Enregistrement introuvable sur ce PC ({rel}) : il a peut-être été fait sur un autre PC"));
                return;
            }
        };
        let (x, rate) = match crate::voice_ui::read_wav(&data) {
            Ok(v) => v,
            Err(e) => {
                self.toast(e);
                return;
            }
        };
        let out_rate = match crate::txaudio::output_rate("") {
            Ok(r) => r,
            Err(e) => {
                self.toast(e);
                return;
            }
        };
        let wave = crate::voice_ui::resample(&x, rate, out_rate);
        self.qrec.stop.store(false, Ordering::SeqCst);
        *self.qrec.playing.lock().unwrap() = Some(q.uuid.clone());
        let (sh, playing, stop) = (self.shared.clone(), self.qrec.playing.clone(), self.qrec.stop.clone());
        std::thread::spawn(move || {
            let _ = crate::txaudio::play_ex(&sh, wave, "", 0.9, &stop, None, false);
            *playing.lock().unwrap() = None;
            sh.ctx.request_repaint();
        });
    }

    /// Boutons d'écoute dans le formulaire (QSO en modification)
    pub(crate) fn qrec_form_buttons(&mut self, ui: &mut egui::Ui) {
        let q = self.form.q.clone();
        let Some(rel) = q.extra.get(FIELD).cloned() else { return };
        let playing = self.qrec.playing.lock().unwrap().as_deref() == Some(q.uuid.as_str());
        let exists = qsorec::path_of(&rel).exists();
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Enregistrement")).color(theme::MUTED()));
            if !exists {
                ui.label(RichText::new(crate::i18n::tr("fait sur un autre PC")).small().color(theme::MUTED()));
                return;
            }
            if ui.button(crate::i18n::tr(if playing { "⏹ Arrêter" } else { "▶ Écouter" })).clicked() {
                self.qrec_play(&q);
            }
            if ui.button(crate::i18n::tr("📂 Ouvrir")).on_hover_text(crate::i18n::tr("Ouvre le fichier WAV avec le lecteur du système")).clicked() {
                crate::qsl::open_file(&qsorec::path_of(&rel));
            }
            if ui.button(crate::i18n::tr("🗑")).on_hover_text(crate::i18n::tr("Effacer cet enregistrement (le QSO reste)")).clicked() {
                let _ = std::fs::remove_file(qsorec::path_of(&rel));
                self.form.q.extra.remove(FIELD);
                self.toast("Enregistrement effacé : enregistrez le QSO pour le retirer de sa ligne");
            }
        });
    }

    pub(crate) fn qrec_window(&mut self, ctx: &egui::Context) {
        if !self.qrec_win {
            return;
        }
        let mut s = self.shared.settings();
        let before = s.clone();
        let mut open = true;
        let (has_audio, cur) = (self.qrec.has_audio(), self.qrec.current());
        egui::Window::new(crate::i18n::tr("🔴 Enregistrement audio des QSO"))
            .id(egui::Id::new("qrec_win"))
            .open(&mut open)
            .default_width(560.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.checkbox(&mut s.rec_on, RichText::new(crate::i18n::tr("Enregistrer chaque QSO")).strong());
                ui.label(RichText::new(crate::i18n::tr("L'audio reçu du poste (le même que celui du waterfall) est enregistré dès que vous tapez un indicatif, avec les secondes qui précèdent, jusqu'à ce que le QSO soit noté. Le fichier est rattaché à la ligne du QSO : clic sur 🔊 dans la liste pour l'écouter. Si vous effacez la saisie sans noter, rien n'est gardé.")).small().color(theme::MUTED()));
                ui.add_space(6.0);
                ui.add_enabled_ui(s.rec_on, |ui| {
                    egui::Grid::new("qrec_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label(crate::i18n::tr("Garder avant l'indicatif"));
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut s.rec_preroll).range(0..=120).suffix(" s"));
                            ui.label(RichText::new(crate::i18n::tr("l'appel du correspondant, avant que vous tapiez son indicatif")).small().color(theme::MUTED()));
                        });
                        ui.end_row();
                        ui.label(crate::i18n::tr("QSO numériques"));
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut s.rec_digital, crate::i18n::tr("aussi les QSO notés par FT8, WSJT-X, VarAC…"));
                            ui.add_enabled(s.rec_digital, egui::DragValue::new(&mut s.rec_digital_secs).range(15..=600).suffix(" s"));
                        });
                        ui.end_row();
                        ui.label(crate::i18n::tr("Effacer après"));
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut s.rec_keep_days).range(0..=3650).suffix(crate::i18n::tr(" jours")));
                            ui.label(RichText::new(crate::i18n::tr("0 = jamais ; le nettoyage se fait au démarrage")).small().color(theme::MUTED()));
                        });
                        ui.end_row();
                    });
                });
                ui.add_space(6.0);
                if s.rec_on {
                    if !has_audio {
                        ui.colored_label(theme::ORANGE(), crate::i18n::tr("Aucun audio reçu : affichez le waterfall et choisissez l'entrée audio du poste (Paramètres › Waterfall)."));
                    } else if let Some(d) = cur {
                        ui.colored_label(theme::RED(), crate::i18n::tr(format!("🔴 QSO en cours d'enregistrement : {} min {:02} s", d.as_secs() / 60, d.as_secs() % 60)));
                    } else {
                        ui.colored_label(theme::GREEN(), crate::i18n::tr("Audio reçu : prêt à enregistrer le prochain QSO."));
                    }
                }
                let (bytes, n) = qsorec::usage();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr(format!("{n} enregistrements, {} Mo (environ 1,4 Mo par minute)", format!("{:.1}", bytes as f64 / 1e6).replace('.', crate::i18n::comma())))).small().color(theme::MUTED()));
                    if ui.small_button(crate::i18n::tr("📂 Dossier")).clicked() {
                        let _ = std::fs::create_dir_all(qsorec::rec_dir());
                        crate::qsl::open_file(&qsorec::rec_dir());
                    }
                });
                ui.label(RichText::new(crate::i18n::tr("Votre propre voix n'est enregistrée que si le poste la renvoie sur sa sortie audio (moniteur). Les enregistrements restent sur ce PC ; ils ne sont pas synchronisés.")).small().color(theme::MUTED()));
            });
        if s != before {
            s.save();
            *self.shared.settings.write().unwrap() = s;
        }
        self.qrec_win = open;
    }
}
