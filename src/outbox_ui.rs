//! Réseau › File d'envoi : état de la connexion et tout ce qui attend le réseau (QSL en ligne automatiques,
//! spots d'activation). Hors ligne, rien n'est perdu : les envois repartent seuls au retour du réseau.
use std::time::Instant;

use eframe::egui::{self, RichText};

use crate::{autospot, netstate, qslnet, theme};

#[derive(Default)]
pub struct Outbox {
    pub open: bool,
    /// dernier retour du réseau traité (pour relancer les spots)
    back: i64,
    next: Option<Instant>,
}

impl super::App {
    /// Nombre d'envois en attente : QSO à envoyer automatiquement (tous services) + spots
    pub(crate) fn outbox_count(&self) -> usize {
        let cfg = self.shared.settings();
        let q: usize = qslnet::ALL
            .iter()
            .filter(|s| s.auto(&cfg))
            .map(|s| qslnet::auto_waiting(*s, &cfg, &self.qsos))
            .sum();
        q + self.autospot.queue.lock().unwrap().len()
    }

    /// Appelé à chaque image : relance les spots en attente quand le réseau revient
    pub(crate) fn outbox_tick(&mut self) {
        let now = Instant::now();
        if self.outbox.next.map(|t| now < t).unwrap_or(false) {
            return;
        }
        self.outbox.next = Some(now + std::time::Duration::from_secs(3));
        if netstate::online() && (netstate::reconnections() != self.outbox.back || !self.autospot.queue.lock().unwrap().is_empty()) {
            self.outbox.back = netstate::reconnections();
            let sh = self.shared.clone();
            self.autospot.flush(&sh);
        }
    }

    /// Texte de la barre d'état : (texte, alerte) ; rien quand tout est envoyé et le réseau présent
    pub(crate) fn outbox_status(&self) -> Option<(String, bool)> {
        let n = self.outbox_count();
        if !netstate::online() {
            return Some((if n > 0 { format!("Hors ligne · {n} en attente") } else { "Hors ligne".to_string() }, true));
        }
        (n > 0).then(|| (format!("File d'envoi : {n} en attente"), false))
    }

    pub(crate) fn outbox_window(&mut self, ctx: &egui::Context) {
        if !self.outbox.open {
            return;
        }
        let mut open = true;
        let cfg = self.shared.settings();
        let mut retry = false;
        let mut check_net: Option<bool> = None;
        egui::Window::new(crate::i18n::tr("📤 File d'envoi"))
            .id(egui::Id::new("outbox_win"))
            .open(&mut open)
            .default_width(560.0)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                let since = chrono::DateTime::from_timestamp_millis(netstate::since_ms())
                    .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
                    .unwrap_or_default();
                if netstate::online() {
                    ui.colored_label(theme::GREEN(), RichText::new(crate::i18n::tr("● En ligne")).strong());
                } else {
                    ui.colored_label(theme::ORANGE(), RichText::new(crate::i18n::tr(format!("● Hors ligne depuis {since}"))).strong());
                    ui.label(
                        RichText::new(crate::i18n::tr("Le carnet, la saisie, le CAT, les modes numériques et la sauvegarde sur clé USB marchent sans réseau. Les envois ci-dessous attendent et repartent seuls au retour du réseau."))
                            .color(theme::MUTED()),
                    );
                }
                ui.add_space(6.0);
                egui::Grid::new("outbox_g").num_columns(3).striped(true).spacing([18.0, 6.0]).show(ui, |ui| {
                    ui.label(RichText::new(crate::i18n::tr("Envoi")).strong());
                    ui.label(RichText::new(crate::i18n::tr("En attente")).strong());
                    ui.label(RichText::new(crate::i18n::tr("État")).strong());
                    ui.end_row();
                    let now = Instant::now();
                    for svc in qslnet::ALL {
                        ui.label(crate::i18n::tr(format!("QSO vers {}", svc.name())));
                        if !svc.auto(&cfg) {
                            ui.label("—");
                            ui.label(RichText::new(crate::i18n::tr("envoi automatique non coché")).color(theme::MUTED()));
                            ui.end_row();
                            continue;
                        }
                        let n = qslnet::auto_waiting(svc, &cfg, &self.qsos);
                        ui.label(crate::i18n::tr(format!("{n}")));
                        let ready = qslnet::ready_calls(svc, &cfg);
                        let st = if ready.is_empty() {
                            ("compte non renseigné (Paramètres › QSL en ligne)".to_string(), theme::ORANGE())
                        } else if self.qauto.pending.as_ref().is_some_and(|p| p.0 == svc) {
                            ("envoi en cours…".to_string(), theme::CYAN())
                        } else if let Some((k, t)) = self.qauto.backoff.iter().filter(|(k, t)| k.0 == svc && **t > now).min_by_key(|(_, t)| **t) {
                            let min = (t.duration_since(now).as_secs() + 59) / 60;
                            let e = self.qauto.errors.get(k).cloned().unwrap_or_default();
                            (format!("erreur ({}) : {e} · nouvel essai dans {min} min", k.1), theme::ORANGE())
                        } else if n == 0 {
                            ("tout est envoyé".to_string(), theme::GREEN())
                        } else if !netstate::online() {
                            ("attend le réseau".to_string(), theme::ORANGE())
                        } else {
                            ("part dans quelques secondes".to_string(), theme::MUTED())
                        };
                        ui.vertical(|ui| {
                            ui.colored_label(st.1, crate::i18n::tr(st.0));
                            for (call, n) in qslnet::auto_blocked(svc, &cfg, &self.qsos) {
                                ui.colored_label(theme::ORANGE(), crate::i18n::tr(qslnet::no_account(svc, &call, n)));
                            }
                        });
                        ui.end_row();
                    }
                    let q = self.autospot.queue.lock().unwrap().clone();
                    ui.label(crate::i18n::tr("Spots d'activation"));
                    ui.label(crate::i18n::tr(format!("{}", q.len())));
                    if q.is_empty() {
                        ui.colored_label(theme::GREEN(), crate::i18n::tr("aucun"));
                    } else {
                        ui.vertical(|ui| {
                            let now_ms = chrono::Utc::now().timestamp_millis();
                            for (s, t) in &q {
                                let age = (now_ms - t) / 60_000;
                                ui.label(crate::i18n::tr(format!(
                                    "{} {} {} kHz {} · fait il y a {age} min",
                                    s.program,
                                    s.refs.first().cloned().unwrap_or_default(),
                                    autospot::fmt_khz(s.khz),
                                    s.mode
                                )));
                            }
                            ui.label(RichText::new(crate::i18n::tr("Un spot de plus de 30 min est abandonné : il annoncerait une fréquence que vous avez peut-être quittée.")).small().color(theme::MUTED()));
                        });
                    }
                    ui.end_row();
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary("Réessayer maintenant")).clicked() {
                        retry = true;
                    }
                    let mut nc = cfg.net_check;
                    if ui
                        .checkbox(&mut nc, crate::i18n::tr("Surveiller la connexion"))
                        .on_hover_text(crate::i18n::tr("Décochez si OndeLog se croit hors ligne alors que le réseau marche (pare-feu qui bloque les essais de connexion)."))
                        .changed()
                    {
                        check_net = Some(nc);
                    }
                });
                ui.label(
                    RichText::new(crate::i18n::tr("Les envois manuels (menu QSL), le cluster DX, APRS-IS et WSPRnet reprennent aussi d'eux-mêmes au retour du réseau. La sauvegarde Nextcloud part à l'arrivée au domicile."))
                        .small()
                        .color(theme::MUTED()),
                );
            });
        if retry {
            let sh = self.shared.clone();
            std::thread::spawn(move || {
                let on = !sh.settings().net_check || netstate::check();
                netstate::set(on);
                sh.ctx.request_repaint();
            });
            self.qauto.backoff.clear();
            self.qauto.errors.clear();
            self.qauto.next = Instant::now();
            self.outbox.next = None;
        }
        if let Some(v) = check_net {
            let mut s = self.shared.settings();
            s.net_check = v;
            s.save();
            *self.shared.settings.write().unwrap() = s;
            if !v {
                netstate::set(true);
            }
        }
        self.outbox.open = open;
    }
}
