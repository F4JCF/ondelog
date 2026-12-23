//! Fenêtre « Satellites » : passages, suivi Doppler du poste (split VFO A / VFO B), rotor azimut + élévation.
use super::{theme, App};
use crate::cat::RigCmd;
use crate::sat::{self, Pass, Sat, Tx};
use chrono::{DateTime, Local, Utc};
use eframe::egui::{self, RichText};
use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct SatUi {
    pub open: bool,
    rx: Option<Receiver<sat::Loaded>>,
    sats: Vec<Sat>,
    txs: BTreeMap<u64, Vec<Tx>>,
    msg: String,
    filter: String,
    show_all: bool,
    tx_idx: usize,
    /// suivi en cours : satellite et transpondeur
    pub tracking: Option<(u64, Tx)>,
    /// fréquence de descente au satellite (Hz), réglable dans un transpondeur linéaire
    sat_down: Option<u64>,
    last_rx: Option<u64>,
    last_tx: Option<u64>,
    last_set: Option<Instant>,
    last_rot: Option<(f64, f64)>,
    last_tick: Option<Instant>,
    live: Option<sat::Look>,
    passes: (String, Vec<Pass>),
    upcoming: Option<(Instant, Vec<(String, u64, Pass)>)>,
    status: String,
}

fn hm(t: DateTime<Utc>) -> String {
    t.with_timezone(&Local).format("%H:%M:%S").to_string()
}

fn mhz(hz: f64) -> String {
    format!("{:.4}", hz / 1e6).replace('.', crate::i18n::comma())
}

impl SatUi {
    fn sat(&self, norad: u64) -> Option<&Sat> {
        self.sats.iter().find(|s| s.norad == norad)
    }
    fn txs_for(&self, norad: u64) -> Vec<Tx> {
        self.txs.get(&norad).cloned().unwrap_or_default().into_iter().filter(|t| self.show_all || t.up.is_some()).collect()
    }
}

impl App {
    fn sat_selected(&self) -> u64 {
        self.shared.settings().sat_last
    }

    /// Champs ADIF d'un QSO par satellite pendant le suivi (LoTW : PROP_MODE et SAT_NAME)
    pub(crate) fn sat_fill(&self, q: &mut crate::db::Qso) {
        let Some((norad, t)) = &self.sat_ui.tracking else { return };
        let Some(s) = self.sat_ui.sat(*norad) else { return };
        q.extra.insert("PROP_MODE".into(), "SAT".into());
        q.extra.insert("SAT_NAME".into(), sat::adif_name(&s.name));
        let down = self.sat_ui.sat_down.unwrap_or(t.center_down());
        if let Some(up) = t.up_for(down) {
            q.freq = up as f64 / 1e6;
            q.band = crate::bands::band_for(q.freq).unwrap_or("").to_string();
        }
        let rx = down as f64 / 1e6;
        q.extra.insert("FREQ_RX".into(), format!("{rx:.6}"));
        if let Some(b) = crate::bands::band_for(rx) {
            q.extra.insert("BAND_RX".into(), b.to_string());
        }
    }

    fn sat_start(&mut self, norad: u64, t: Tx) {
        if norad == crate::qo100::NORAD {
            // géostationnaire : ni passage ni Doppler à suivre
            self.sat_ui.status = "QO-100 est fixe dans le ciel : choisissez Transmission › QO-100 dans la saisie du QSO".into();
            return;
        }
        if !self.shared.status(|s| s.rig.is_some()) {
            self.sat_ui.status = "Connectez d'abord le poste (Paramètres › Poste)".into();
            return;
        }
        let (down_mode, up_mode) = t.rig_modes();
        self.shared.rig_cmd(RigCmd::Mode(down_mode));
        if t.up.is_some() {
            self.shared.rig_cmd(RigCmd::Split(true));
            self.shared.rig_cmd(RigCmd::TxMode(up_mode));
        }
        if let Some(tone) = t.tone {
            self.shared.rig_cmd(RigCmd::Tone(Some(tone)));
        }
        let name = self.sat_ui.sat(norad).map(|s| s.name.clone()).unwrap_or_default();
        self.sat_ui.status = format!(
            "Suivi de {name} : réception VFO A, émission VFO B (split){}",
            t.tone.map(|x| crate::i18n::tr(format!(", tonalité {x} Hz").replace('.', crate::i18n::comma()))).unwrap_or_default()
        );
        self.sat_ui.sat_down = Some(t.center_down());
        self.sat_ui.last_rx = None;
        self.sat_ui.last_tx = None;
        self.sat_ui.last_rot = None;
        self.sat_ui.tracking = Some((norad, t));
    }

    fn sat_stop(&mut self) {
        if let Some((_, t)) = self.sat_ui.tracking.take() {
            if t.up.is_some() {
                self.shared.rig_cmd(RigCmd::Split(false));
            }
            if t.tone.is_some() {
                self.shared.rig_cmd(RigCmd::Tone(None));
            }
            self.sat_ui.status = "Suivi arrêté".into();
        }
    }

    /// Calcul temps réel (chaque seconde) : position, Doppler, rotor ; tourne aussi fenêtre fermée pendant un suivi
    fn sat_tick(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.sat_ui.rx {
            if let Ok(l) = rx.try_recv() {
                self.sat_ui.sats = l.sats;
                self.sat_ui.txs = sat::by_norad(&l.txs);
                self.sat_ui.msg = format!("{} satellites — {}", self.sat_ui.sats.len(), l.msg);
                self.sat_ui.rx = None;
                self.sat_ui.passes.0.clear();
                self.sat_ui.upcoming = None;
            }
        }
        if !self.sat_ui.open && self.sat_ui.tracking.is_none() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.sat_ui.last_tick.map(|t| t.elapsed() < Duration::from_millis(900)).unwrap_or(false) {
            return;
        }
        self.sat_ui.last_tick = Some(Instant::now());
        let Some((lat, lon)) = self.carte_home() else { return };
        let norad = self.sat_ui.tracking.as_ref().map(|x| x.0).unwrap_or(self.sat_selected());
        let now = Utc::now();
        let look = self.sat_ui.sat(norad).and_then(|s| s.look(lat, lon, now).ok());
        self.sat_ui.live = look;
        let (Some(l), Some((_, t))) = (look, self.sat_ui.tracking.clone()) else { return };
        // transpondeur linéaire : l'opérateur a tourné le VFO -> on suit sa position
        if t.linear() {
            if let (Some(last), Some(set)) = (self.sat_ui.last_rx, self.sat_ui.last_set) {
                let cur = self.shared.status(|s| s.rig.as_ref().map(|r| (r.freq * 1e6).round() as i64));
                if let Some(cur) = cur {
                    if set.elapsed() > Duration::from_millis(2500) && (cur - last as i64).abs() > 30 {
                        let f = sat::at_sat(cur as f64, l.range_rate) as u64;
                        self.sat_ui.sat_down = Some(f.clamp(t.down, t.down_hi.unwrap_or(t.down)));
                        self.sat_ui.last_rx = Some(cur as u64);
                    }
                }
            }
        }
        let down = self.sat_ui.sat_down.unwrap_or(t.center_down());
        let step = if t.linear() { 10.0 } else { 100.0 };
        let rx = ((sat::doppler(down as f64, l.range_rate) / step).round() * step) as u64;
        if self.sat_ui.last_rx != Some(rx) {
            self.shared.rig_cmd(RigCmd::Freq(rx as f64 / 1e6));
            self.sat_ui.last_rx = Some(rx);
            self.sat_ui.last_set = Some(Instant::now());
        }
        if let Some(up) = t.up_for(down) {
            let tx = ((sat::uplink(up as f64, l.range_rate) / step).round() * step) as u64;
            if self.sat_ui.last_tx != Some(tx) {
                self.shared.rig_cmd(RigCmd::TxFreq(tx as f64 / 1e6));
                self.sat_ui.last_tx = Some(tx);
            }
        }
        let s = self.shared.settings();
        if s.sat_rotor && s.rot_backend != "none" && l.el > -2.0 {
            let el = l.el.max(0.0);
            let far = self.sat_ui.last_rot.map(|(a, e)| ((a - l.az + 540.0).rem_euclid(360.0) - 180.0).abs() > 2.0 || (e - el).abs() > 2.0).unwrap_or(true);
            if far {
                self.rotor.send(crate::rotor::Cmd::GotoAzEl(l.az, el));
                self.sat_ui.last_rot = Some((l.az, el));
            }
        }
    }

    pub(crate) fn sat_window(&mut self, ctx: &egui::Context) {
        self.sat_tick(ctx);
        if !self.sat_ui.open {
            return;
        }
        if self.sat_ui.sats.is_empty() && self.sat_ui.rx.is_none() && self.sat_ui.msg.is_empty() {
            self.sat_ui.msg = "Chargement des orbites…".into();
            self.sat_ui.rx = Some(sat::load(false));
        }
        let s = self.shared.settings();
        let mut ns = s.clone();
        let home = self.carte_home();
        let now = Utc::now();
        // liste des satellites affichés
        let flt = self.sat_ui.filter.trim().to_uppercase();
        let mut list: Vec<(u64, String)> = self
            .sat_ui
            .sats
            .iter()
            .filter(|x| flt.is_empty() || x.name.to_uppercase().contains(&flt) || x.norad.to_string() == flt)
            .filter(|x| !self.sat_ui.txs_for(x.norad).is_empty())
            .map(|x| (x.norad, x.name.clone()))
            .collect();
        list.sort_by(|a, b| a.1.cmp(&b.1));
        list.dedup_by_key(|x| x.0);
        let sel = s.sat_last;
        let txs = self.sat_ui.txs_for(sel);
        if self.sat_ui.tx_idx >= txs.len() {
            self.sat_ui.tx_idx = 0;
        }
        // passages du satellite choisi (recalculés à chaque minute ou au changement)
        let key = format!("{sel}|{}|{:?}|{}", ns.sat_min_el, home, now.timestamp() / 60);
        if self.sat_ui.passes.0 != key {
            let ps = match (self.sat_ui.sat(sel), home) {
                (Some(x), Some((la, lo))) => x.passes(la, lo, now, 24, ns.sat_min_el as f64),
                _ => vec![],
            };
            self.sat_ui.passes = (key, ps);
        }
        // prochains passages de tous les satellites avec liaison montante (toutes les 5 min)
        if home.is_some() && !self.sat_ui.sats.is_empty() && self.sat_ui.upcoming.as_ref().map(|u| u.0.elapsed() > Duration::from_secs(300)).unwrap_or(true) {
            let (la, lo) = home.unwrap();
            let mut all = vec![];
            for x in &self.sat_ui.sats {
                if self.sat_ui.txs.get(&x.norad).map(|v| v.iter().any(|t| t.up.is_some())).unwrap_or(false) {
                    for p in x.passes(la, lo, now, 12, ns.sat_min_el as f64) {
                        all.push((x.name.clone(), x.norad, p));
                    }
                }
            }
            all.sort_by_key(|x| x.2.aos);
            all.truncate(20);
            self.sat_ui.upcoming = Some((Instant::now(), all));
        }

        let mut start: Option<(u64, Tx)> = None;
        let mut stop = false;
        let mut reload = false;
        let mut open = true;
        let tracking = self.sat_ui.tracking.clone();
        egui::Window::new(crate::i18n::tr("🚀 Satellites")).open(&mut open).default_size([720.0, 640.0]).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            if home.is_none() {
                ui.colored_label(theme::ORANGE(), crate::i18n::tr("Indiquez le locator de la station (Station › Profils) pour calculer les passages."));
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.sat_ui.filter).hint_text(crate::i18n::tr("Filtrer (ISS, SO-50, RS-44…)")).desired_width(200.0));
                ui.checkbox(&mut self.sat_ui.show_all, crate::i18n::tr("Aussi les balises (sans liaison montante)"));
                if ui.button(crate::i18n::tr("⟳ Actualiser les données")).on_hover_text(crate::i18n::tr("Orbites CelesTrak et transpondeurs SatNOGS")).clicked() {
                    reload = true;
                }
            });
            egui::Grid::new("satg").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Satellite"));
                let cur = list.iter().find(|x| x.0 == sel).map(|x| format!("{}  ({})", x.1, x.0)).unwrap_or("à choisir".into());
                ui.add_enabled_ui(tracking.is_none(), |ui| {
                    egui::ComboBox::from_id_salt("satsel").width(380.0).selected_text(crate::i18n::tr(cur)).height(400.0).show_ui(ui, |ui| {
                        for (n, name) in &list {
                            ui.selectable_value(&mut ns.sat_last, *n, crate::i18n::tr(format!("{name}  ({n})")));
                        }
                    });
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Transpondeur"));
                let cur = txs.get(self.sat_ui.tx_idx).map(|t| t.desc.clone()).unwrap_or("—".into());
                ui.add_enabled_ui(tracking.is_none(), |ui| {
                    egui::ComboBox::from_id_salt("sattx").width(380.0).selected_text(crate::i18n::tr(cur)).show_ui(ui, |ui| {
                        for (i, t) in txs.iter().enumerate() {
                            ui.selectable_value(&mut self.sat_ui.tx_idx, i, crate::i18n::tr(&t.desc));
                        }
                    });
                });
                ui.end_row();
            });
            if let Some(t) = txs.get(self.sat_ui.tx_idx) {
                let mut txt = crate::i18n::tr(format!("Descente {} MHz", mhz(t.down as f64)));
                if let Some(h) = t.down_hi {
                    txt = crate::i18n::tr(format!("Descente {} – {} MHz", mhz(t.down as f64), mhz(h as f64)));
                }
                if let Some(u) = t.up {
                    txt += &match t.up_hi {
                        Some(h) => crate::i18n::tr(format!("   Montée {} – {} MHz", mhz(u as f64), mhz(h as f64))),
                        None => crate::i18n::tr(format!("   Montée {} MHz", mhz(u as f64))),
                    };
                }
                txt += &format!("   {}{}", t.mode, if t.invert { crate::i18n::tr(" inversé") } else { String::new() });
                if let Some(x) = t.tone {
                    txt += &format!("   CTCSS {x} Hz").replace('.', crate::i18n::comma());
                }
                if let Some(x) = self.sat_ui.sat(sel) {
                    let age = (now - x.epoch()).num_days();
                    txt += &crate::i18n::tr(format!("   · orbite du {} ({age} j)", x.epoch().format("%d/%m/%Y")));
                }
                ui.label(RichText::new(txt).small().color(theme::MUTED()));
            }
            ui.separator();
            // temps réel
            if let Some(l) = self.sat_ui.live {
                let vis = l.el > 0.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr(format!("Azimut {:.0}°   Élévation {:.1}°   Distance {:.0} km   Vitesse radiale {:+.2} km/s", l.az, l.el, l.range_km, l.range_rate / 1000.0).replace('.', crate::i18n::comma()))).size(15.0).color(theme::TEXT()));
                    if vis {
                        ui.label(RichText::new(crate::i18n::tr(" VISIBLE ")).strong().color(theme::BG()).background_color(theme::GREEN()));
                    }
                });
                if let Some(p) = self.sat_ui.passes.1.first() {
                    if !vis && p.aos > now {
                        let m = (p.aos - now).num_seconds();
                        ui.label(RichText::new(crate::i18n::tr(format!("Prochain passage dans {} h {:02} min ({}), élévation max {:.0}°", m / 3600, (m % 3600) / 60, hm(p.aos), p.max_el))).color(theme::CYAN()));
                    }
                }
                let t = tracking.as_ref().map(|x| x.1.clone()).or_else(|| txs.get(self.sat_ui.tx_idx).cloned());
                if let Some(t) = t {
                    let down = if tracking.is_some() { self.sat_ui.sat_down.unwrap_or(t.center_down()) } else { t.center_down() };
                    let rx = sat::doppler(down as f64, l.range_rate);
                    let mut s = crate::i18n::tr(format!("Réception {} MHz ({:+.0} Hz)", mhz(rx), rx - down as f64));
                    if let Some(up) = t.up_for(down) {
                        let tx = sat::uplink(up as f64, l.range_rate);
                        s += &crate::i18n::tr(format!("    Émission {} MHz ({:+.0} Hz)", mhz(tx), tx - up as f64));
                    }
                    ui.label(RichText::new(s).size(15.0).color(theme::AMBER()));
                    if tracking.is_some() && t.linear() {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Position dans le transpondeur (au satellite)"));
                            let mut khz = down as f64 / 1e3;
                            let r = ui.add(egui::DragValue::new(&mut khz).range(t.down as f64 / 1e3..=t.down_hi.unwrap_or(t.down) as f64 / 1e3).speed(0.05).fixed_decimals(2).suffix(" kHz"));
                            if r.changed() {
                                self.sat_ui.sat_down = Some((khz * 1e3) as u64);
                            }
                        });
                    }
                }
            } else if !self.sat_ui.sats.is_empty() && sel != 0 {
                ui.label(RichText::new(crate::i18n::tr("Position indisponible (orbite trop ancienne ?)")).color(theme::MUTED()));
            }
            ui.horizontal(|ui| {
                if tracking.is_some() {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("■ Arrêter le suivi")).color(egui::Color32::WHITE)).fill(theme::RED())).clicked() {
                        stop = true;
                    }
                } else {
                    let ok = txs.get(self.sat_ui.tx_idx).is_some();
                    if ui.add_enabled(ok, egui::Button::new(RichText::new(crate::i18n::tr("▶ Suivre ce satellite")).color(egui::Color32::WHITE)).fill(theme::ACCENT()))
                        .on_hover_text(crate::i18n::tr("Règle le poste (VFO A en réception, VFO B en émission, split) et corrige le Doppler chaque seconde. Dans un transpondeur linéaire, tournez le VFO : l'émission suit."))
                        .clicked()
                    {
                        start = txs.get(self.sat_ui.tx_idx).cloned().map(|t| (sel, t));
                    }
                }
                ui.checkbox(&mut ns.sat_rotor, crate::i18n::tr("Piloter le rotor")).on_hover_text(crate::i18n::tr("Rotor réglé dans Trafic › Rotor d'antenne ; cochez « azimut + élévation » s'il en a une."));
                ui.label(crate::i18n::tr("Passages au-dessus de"));
                ui.add(egui::DragValue::new(&mut ns.sat_min_el).range(0..=60).suffix("°"));
            });
            if !self.sat_ui.status.is_empty() {
                ui.label(RichText::new(crate::i18n::tr(&self.sat_ui.status)).color(theme::CYAN()));
            }
            if tracking.is_some() {
                ui.label(RichText::new(crate::i18n::tr("Les QSO enregistrés pendant le suivi portent PROP_MODE = SAT et le nom du satellite (pour LoTW), avec les fréquences de montée et de descente.")).small().color(theme::MUTED()));
            }
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("PASSAGES DES 24 PROCHAINES HEURES (heure locale)")).small().color(theme::MUTED()));
            egui::ScrollArea::vertical().id_salt("satp").max_height(150.0).show(ui, |ui| {
                egui::Grid::new("satpass").striped(true).num_columns(6).spacing([16.0, 4.0]).show(ui, |ui| {
                    for h in ["Date", "Début", "Fin", "Élév. max", "Azimuts", "Durée"] {
                        ui.label(RichText::new(crate::i18n::tr(h)).strong());
                    }
                    ui.end_row();
                    for p in self.sat_ui.passes.1.iter().take(15) {
                        let d = (p.los - p.aos).num_seconds();
                        ui.label(crate::i18n::tr(p.aos.with_timezone(&Local).format("%d/%m").to_string()));
                        ui.label(crate::i18n::tr(if p.ongoing { "en cours".into() } else { hm(p.aos) }));
                        ui.label(crate::i18n::tr(hm(p.los)));
                        ui.label(RichText::new(crate::i18n::tr(format!("{:.0}°", p.max_el))).color(if p.max_el >= 30.0 { theme::GREEN() } else { theme::TEXT() }));
                        ui.label(crate::i18n::tr(format!("{:.0}° → {:.0}°", p.az_aos, p.az_los)));
                        ui.label(crate::i18n::tr(format!("{} min {:02}", d / 60, d % 60)));
                        ui.end_row();
                    }
                });
            });
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("PROCHAINS PASSAGES, TOUS SATELLITES AVEC LIAISON MONTANTE (12 h)")).small().color(theme::MUTED()));
            let mut pick = None;
            egui::ScrollArea::vertical().id_salt("satu").max_height(170.0).show(ui, |ui| {
                egui::Grid::new("satup").striped(true).num_columns(5).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (name, n, p) in self.sat_ui.upcoming.as_ref().map(|u| u.1.as_slice()).unwrap_or(&[]) {
                        if ui.add_enabled(tracking.is_none(), egui::Button::new(crate::i18n::tr(name.as_str())).frame(false)).on_hover_text(crate::i18n::tr("Choisir ce satellite")).clicked() {
                            pick = Some(*n);
                        }
                        ui.label(crate::i18n::tr(if p.ongoing { "en cours".into() } else { hm(p.aos) }));
                        ui.label(crate::i18n::tr(hm(p.los)));
                        ui.label(RichText::new(crate::i18n::tr(format!("{:.0}°", p.max_el))).color(if p.max_el >= 30.0 { theme::GREEN() } else { theme::TEXT() }));
                        ui.label(crate::i18n::tr(format!("{:.0}° → {:.0}°", p.az_aos, p.az_los)));
                        ui.end_row();
                    }
                });
            });
            if let Some(n) = pick {
                ns.sat_last = n;
            }
            ui.label(RichText::new(self.sat_ui.msg.split(" ; ").map(crate::i18n::tr).collect::<Vec<_>>().join(" ; ")).small().color(theme::MUTED()));
        });
        if ns.sat_last != s.sat_last {
            self.sat_ui.tx_idx = 0;
        }
        if ns != s {
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        }
        if reload {
            self.sat_ui.msg = "Téléchargement des orbites et des transpondeurs…".into();
            self.sat_ui.rx = Some(sat::load(true));
        }
        if let Some((n, t)) = start {
            self.sat_start(n, t);
        }
        if stop {
            self.sat_stop();
        }
        if !open {
            self.sat_ui.open = false;
        }
    }
}
