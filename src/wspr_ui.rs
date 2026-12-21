//! Fenêtre WSPR : balise d'émission (créneaux de 2 minutes) et carte des stations qui ont entendu votre signal.
use crate::carte;
use crate::carte_ui::Proj;
use crate::theme;
use crate::wspr::{self, Spot};
use eframe::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct WsprUi {
    pub open: bool,
    tab: u8,
    /// balise en marche (continue même fenêtre fermée)
    pub running: bool,
    /// créneau (début, s Unix) déjà décidé : émission ou non
    decided: Option<(f64, bool)>,
    /// émission en cours : début et fin prévus
    pub tx: Arc<Mutex<Option<(f64, String)>>>,
    stop: Arc<AtomicBool>,
    pub log: Vec<String>,
    errs: Arc<Mutex<Vec<String>>>,
    /// reports : (moment de la demande, résultat)
    spots: Arc<Mutex<Option<Result<Vec<Spot>, String>>>>,
    fetching: Arc<AtomicBool>,
    fetched_at: Option<Instant>,
    hours: u32,
    heard_me: bool,
    band_filter: String,
    zoom: f32,
    center: (f64, f64),
    sel: Option<usize>,
    /// réception (écoute et décodage des créneaux)
    pub rx_on: bool,
    rx: Option<RxListener>,
    pub rx_st: Arc<Mutex<RxState>>,
}

#[derive(Default)]
pub struct RxState {
    pub heard: Vec<wspr::Heard>,
    pub status: String,
    /// indicatif, locator, fréquence cadran (MHz), envoi à WSPRnet
    pub cfg: (String, String, f64, bool),
    /// créneaux où l'on a émis : pas de décodage
    pub tx_slots: Vec<i64>,
    pub uploaded: usize,
    pub upload_err: Option<String>,
    pub decoding: bool,
}

pub struct RxListener {
    stop: Arc<AtomicBool>,
}

impl Drop for RxListener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Fil d'écoute : garde l'audio de chaque créneau de 2 minutes puis le décode
fn rx_start(st: Arc<Mutex<RxState>>, ctx: egui::Context) -> RxListener {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let rx = crate::audio::subscribe();
    std::thread::spawn(move || {
        let mut buf: Vec<f32> = vec![];
        let mut rate = 48_000u32;
        let mut cur: Option<i64> = None;
        let mut partial = true;
        let mut done = false;
        st.lock().unwrap().status = "écoute : attente du début du prochain créneau".into();
        while !s2.load(Ordering::SeqCst) {
            let (blk, r) = match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(x) => x,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            };
            let now = crate::txaudio::now_secs() + crate::dig::clock_offset();
            let slot = (now / 120.0).floor() as i64 * 120;
            if cur != Some(slot) || r != rate {
                // début d'un créneau : l'enregistrement n'est complet que s'il commence dans les 2 premières secondes
                partial = cur.is_none() || r != rate || now - slot as f64 > 2.0;
                cur = Some(slot);
                rate = r;
                buf.clear();
                done = false;
            }
            if done {
                continue;
            }
            buf.extend_from_slice(&blk);
            if now - slot as f64 >= 115.0 {
                done = true;
                let skip = st.lock().unwrap().tx_slots.contains(&slot);
                if partial || skip {
                    st.lock().unwrap().status = if skip { "créneau d'émission : pas de décodage".into() } else { "écoute : attente du début du prochain créneau".into() };
                    continue;
                }
                let samples = std::mem::take(&mut buf);
                let (st2, ctx2) = (st.clone(), ctx.clone());
                std::thread::spawn(move || {
                    st2.lock().unwrap().decoding = true;
                    let x = crate::dig::resample(&samples, rate, 12_000);
                    let list = wspr::decode_capture(slot, &x);
                    let hm = chrono::DateTime::from_timestamp(slot, 0).map(|d| d.format("%H:%M").to_string()).unwrap_or_default();
                    let cfg = {
                        let mut g = st2.lock().unwrap();
                        g.decoding = false;
                        g.status = format!("créneau de {hm} UTC : {} station(s) décodée(s)", list.len());
                        g.heard.extend(list.iter().cloned());
                        let n = g.heard.len();
                        if n > 2000 {
                            g.heard.drain(..n - 2000);
                        }
                        g.cfg.clone()
                    };
                    ctx2.request_repaint();
                    if cfg.3 && !list.is_empty() && !cfg.0.is_empty() && cfg.1.len() >= 4 {
                        let r = wspr::upload(&cfg.0, &cfg.1, cfg.2, &list);
                        let mut g = st2.lock().unwrap();
                        match r {
                            Ok(n) => {
                                g.uploaded += n;
                                g.upload_err = None;
                            }
                            Err(e) => g.upload_err = Some(e),
                        }
                    }
                });
            }
        }
    });
    RxListener { stop }
}

impl Default for WsprUi {
    fn default() -> Self {
        WsprUi {
            open: false,
            tab: 0,
            running: false,
            decided: None,
            tx: Default::default(),
            stop: Default::default(),
            log: vec![],
            errs: Default::default(),
            spots: Default::default(),
            fetching: Default::default(),
            fetched_at: None,
            hours: 24,
            heard_me: true,
            band_filter: String::new(),
            zoom: 1.0,
            center: (20.0, 0.0),
            sel: None,
            rx_on: false,
            rx: None,
            rx_st: Default::default(),
        }
    }
}

fn snr_color(snr: i32) -> Color32 {
    if snr >= -10 {
        Color32::from_rgb(230, 70, 60)
    } else if snr >= -18 {
        Color32::from_rgb(240, 170, 40)
    } else if snr >= -24 {
        Color32::from_rgb(70, 190, 90)
    } else {
        Color32::from_rgb(80, 150, 230)
    }
}

impl super::App {
    fn wspr_identity(&self) -> (String, String) {
        let p = self.active_profile();
        let call = p.map(|p| p.station_callsign.clone()).unwrap_or_default().to_uppercase();
        let grid: String = p.map(|p| p.my_gridsquare.clone()).unwrap_or_default().to_uppercase().chars().take(4).collect();
        (call, grid)
    }

    /// Appelé à chaque image : gère les créneaux de la balise
    pub(crate) fn wspr_tick(&mut self) {
        let errs: Vec<String> = std::mem::take(&mut *self.wspr_ui.errs.lock().unwrap());
        for e in errs {
            self.wspr_ui.log.push(format!("{} : erreur d'émission : {e}", chrono::Utc::now().format("%H:%M")));
            self.wspr_ui.running = false;
            self.toast(format!("WSPR arrêté : {e}"));
        }
        // réception
        if self.wspr_ui.rx_on != self.wspr_ui.rx.is_some() {
            self.wspr_ui.rx = if self.wspr_ui.rx_on { Some(rx_start(self.wspr_ui.rx_st.clone(), self.shared.ctx.clone())) } else { None };
        }
        if self.wspr_ui.rx_on {
            let s = self.shared.settings();
            let (call, _) = self.wspr_identity();
            let grid: String = self.active_profile().map(|p| p.my_gridsquare.clone()).unwrap_or_default().to_uppercase().chars().take(6).collect();
            let dial = wspr::BANDS.iter().find(|b| b.0 == s.wspr_band).map(|b| b.1).unwrap_or(14.0956);
            self.wspr_ui.rx_st.lock().unwrap().cfg = (call, grid, dial, s.wspr_upload);
        }
        if !self.wspr_ui.running {
            return;
        }
        let busy = self.wspr_ui.tx.lock().unwrap().is_some();
        if busy {
            return;
        }
        let ofs = crate::dig::clock_offset();
        let now = crate::txaudio::now_secs() + ofs;
        let slot = wspr::next_slot(now, 0.0);
        let decided = match self.wspr_ui.decided {
            Some((s, d)) if s == slot => d,
            _ => {
                let s = self.shared.settings();
                let d = rand::random::<f64>() * 100.0 < s.wspr_pct as f64;
                self.wspr_ui.decided = Some((slot, d));
                d
            }
        };
        // départ 2 s avant le créneau : le temps d'ouvrir la sortie audio
        if !decided || slot - now > 2.0 {
            return;
        }
        let other_tx = self.dig_engine.as_ref().map(|e| e.st.lock().unwrap().transmitting).unwrap_or(false);
        if other_tx {
            self.wspr_ui.log.push(format!("{} : créneau sauté (émission FT8 en cours)", chrono::Utc::now().format("%H:%M")));
            self.wspr_ui.decided = Some((slot, false));
            return;
        }
        let s = self.shared.settings();
        let (call, grid) = self.wspr_identity();
        let sym = match wspr::encode(&call, &grid, s.wspr_dbm) {
            Ok(v) => v,
            Err(e) => {
                self.wspr_ui.running = false;
                self.toast(format!("WSPR : {e}"));
                return;
            }
        };
        let out_rate = match crate::txaudio::output_rate(&s.dig_out) {
            Ok(r) => r,
            Err(e) => {
                self.wspr_ui.running = false;
                self.toast(format!("WSPR : {e}"));
                return;
            }
        };
        // le signal occupe 6 Hz : la tonalité 0 est 3 Hz sous la fréquence choisie
        let f0 = s.wspr_offset as f64 - 1.5 * wspr::TONE_HZ;
        let wave = wspr::synth(&sym, out_rate, f0);
        let dial = wspr::BANDS.iter().find(|b| b.0 == s.wspr_band).map(|b| b.1).unwrap_or(14.0956);
        let msg = format!("{call} {grid} {}", s.wspr_dbm);
        let label = format!("{} UTC · {} · {:.6} MHz · {msg}", chrono::DateTime::from_timestamp(slot as i64, 0).map(|d| d.format("%H:%M").to_string()).unwrap_or_default(), s.wspr_band, dial + s.wspr_offset as f64 / 1e6);
        *self.wspr_ui.tx.lock().unwrap() = Some((slot, label.clone()));
        {
            let mut g = self.wspr_ui.rx_st.lock().unwrap();
            g.tx_slots.push(slot as i64);
            let n = g.tx_slots.len();
            if n > 50 {
                g.tx_slots.drain(..n - 50);
            }
        }
        self.wspr_ui.stop.store(false, Ordering::SeqCst);
        let (sh, tx, stop, errs) = (self.shared.clone(), self.wspr_ui.tx.clone(), self.wspr_ui.stop.clone(), self.wspr_ui.errs.clone());
        let (dev, level) = (s.dig_out.clone(), s.dig_level);
        let start_at = slot + 1.0 - ofs;
        std::thread::spawn(move || {
            let r = crate::txaudio::play_ex(&sh, wave, &dev, level, &stop, Some(start_at), true);
            if let Err(e) = r {
                errs.lock().unwrap().push(e);
            }
            *tx.lock().unwrap() = None;
            sh.ctx.request_repaint();
        });
        self.wspr_ui.log.push(format!("Émission {label}"));
        if self.wspr_ui.log.len() > 200 {
            self.wspr_ui.log.remove(0);
        }
    }

    fn wspr_start(&mut self) {
        let s = self.shared.settings();
        let (call, grid) = self.wspr_identity();
        if let Err(e) = wspr::encode(&call, &grid, s.wspr_dbm) {
            self.toast(format!("WSPR : {e}"));
            return;
        }
        if let Some(b) = wspr::BANDS.iter().find(|b| b.0 == s.wspr_band) {
            self.shared.rig_cmd(crate::cat::RigCmd::Freq(b.1));
        }
        // WSPR : toujours en USB données
        self.shared.rig_cmd(crate::cat::RigCmd::Mode("PKTUSB".into()));
        self.wspr_ui.decided = None;
        self.wspr_ui.running = true;
        self.wspr_ui.rx_on = true;
        self.wspr_ui.log.push(format!("{} : balise en marche sur {}", chrono::Utc::now().format("%H:%M"), s.wspr_band));
    }

    fn wspr_stop(&mut self) {
        self.wspr_ui.running = false;
        self.wspr_ui.stop.store(true, Ordering::SeqCst);
        self.wspr_ui.log.push(format!("{} : balise arrêtée", chrono::Utc::now().format("%H:%M")));
    }

    fn wspr_fetch(&mut self) {
        if self.wspr_ui.fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let (call, _) = self.wspr_identity();
        let (spots, fetching, heard_me, hours, ctx) = (self.wspr_ui.spots.clone(), self.wspr_ui.fetching.clone(), self.wspr_ui.heard_me, self.wspr_ui.hours, self.shared.ctx.clone());
        self.wspr_ui.fetched_at = Some(Instant::now());
        self.wspr_ui.sel = None;
        std::thread::spawn(move || {
            let r = wspr::fetch(&call, heard_me, hours);
            *spots.lock().unwrap() = Some(r);
            fetching.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    pub(crate) fn wspr_window(&mut self, ctx: &egui::Context) {
        if !self.wspr_ui.open {
            return;
        }
        let mut open = true;
        let mut s = self.shared.settings();
        let before = s.clone();
        let (call, grid) = self.wspr_identity();
        let home = self.carte_home();
        let mut start = false;
        let mut stop = false;
        let mut fetch = false;
        if self.wspr_ui.tab == 1 && !self.wspr_ui.fetching.load(Ordering::SeqCst) && self.wspr_ui.fetched_at.map(|t| t.elapsed() > Duration::from_secs(300)).unwrap_or(true) {
            fetch = true;
        }
        self.carte_textures(ctx);
        let tx_now = self.wspr_ui.tx.lock().unwrap().clone();
        egui::Window::new(crate::i18n::tr("📶 WSPR"))
            .id(egui::Id::new("wspr_win"))
            .open(&mut open)
            .default_size([900.0, 600.0])
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.wspr_ui.tab, 0, crate::i18n::tr("Balise (émission)"));
                    ui.selectable_value(&mut self.wspr_ui.tab, 2, crate::i18n::tr("Réception"));
                    ui.selectable_value(&mut self.wspr_ui.tab, 1, crate::i18n::tr("Carte des reports"));
                });
                ui.separator();
                if self.wspr_ui.tab == 0 {
                    egui::Grid::new("wspr_tx").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        ui.label(crate::i18n::tr("Message"));
                        let ok = wspr::encode(&call, &grid, s.wspr_dbm);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{call} {grid} {}", s.wspr_dbm)).monospace().strong());
                            match &ok {
                                Ok(_) => ui.label(RichText::new(crate::i18n::tr("(indicatif et locator du profil actif)")).small().color(theme::MUTED())),
                                Err(e) => ui.colored_label(theme::RED(), crate::i18n::tr(e.as_str())),
                            };
                        });
                        ui.end_row();
                        ui.label(crate::i18n::tr("Bande"));
                        egui::ComboBox::from_id_salt("wspr_band").selected_text(&s.wspr_band).show_ui(ui, |ui| {
                            for (b, f) in wspr::BANDS {
                                ui.selectable_value(&mut s.wspr_band, b.to_string(), format!("{b}  ({f:.4} MHz)"));
                            }
                        });
                        ui.end_row();
                        ui.label(crate::i18n::tr("Fréquence audio"));
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut s.wspr_offset).range(1400..=1600).suffix(" Hz"));
                            let dial = wspr::BANDS.iter().find(|b| b.0 == s.wspr_band).map(|b| b.1).unwrap_or(0.0);
                            ui.label(RichText::new(crate::i18n::tr(format!("signal émis sur {:.6} MHz (fenêtre WSPR : 1 400 à 1 600 Hz)", dial + s.wspr_offset as f64 / 1e6))).small().color(theme::MUTED()));
                        });
                        ui.end_row();
                        ui.label(crate::i18n::tr("Puissance annoncée"));
                        ui.horizontal(|ui| {
                            let mut d = s.wspr_dbm;
                            egui::ComboBox::from_id_salt("wspr_dbm").selected_text(format!("{d} dBm")).show_ui(ui, |ui| {
                                for c in (0..=60).filter(|&c| wspr::valid_dbm(c)) {
                                    let w = wspr::watts_of_dbm(c);
                                    let wt = if w < 1.0 { format!("{:.0} mW", w * 1000.0) } else { format!("{w:.0} W") };
                                    ui.selectable_value(&mut d, c, format!("{c} dBm  ({wt})"));
                                }
                            });
                            s.wspr_dbm = d;
                            let w: f64 = self.form.q.tx_pwr.trim().replace(',', ".").parse().unwrap_or(0.0);
                            if w > 0.0 && ui.small_button(crate::i18n::tr(format!("= {w} W"))).on_hover_text(crate::i18n::tr("Puissance du formulaire de saisie")).clicked() {
                                s.wspr_dbm = wspr::dbm_of_watts(w);
                            }
                            ui.label(RichText::new(crate::i18n::tr("à régler comme la puissance réelle du poste (5 W = 37 dBm conseillé)")).small().color(theme::MUTED()));
                        });
                        ui.end_row();
                        ui.label(crate::i18n::tr("Émission"));
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut s.wspr_pct).range(0..=100).suffix(" %"));
                            ui.label(RichText::new(crate::i18n::tr("des créneaux de 2 minutes (20 % conseillé : les autres servent à écouter)")).small().color(theme::MUTED()));
                        });
                        ui.end_row();
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if self.wspr_ui.running {
                            if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("⏹ Arrêter la balise")).strong()).fill(theme::RED().gamma_multiply(0.6))).clicked() {
                                stop = true;
                            }
                        } else if ui.add_enabled(wspr::encode(&call, &grid, s.wspr_dbm).is_ok(), theme::primary("▶ Démarrer la balise")).clicked() {
                            start = true;
                        }
                        let now = crate::txaudio::now_secs() + crate::dig::clock_offset();
                        if let Some((slot, l)) = &tx_now {
                            let el = (now - slot - 1.0).max(0.0);
                            ui.colored_label(theme::RED(), crate::i18n::tr(format!("● ÉMISSION {:.0} / {:.0} s — {l}", el, wspr::TX_SECS)));
                            ui.ctx().request_repaint_after(Duration::from_millis(500));
                        } else if self.wspr_ui.running {
                            let next = wspr::next_slot(now, 0.0);
                            let d = self.wspr_ui.decided.filter(|x| x.0 == next).map(|x| x.1);
                            let t = match d {
                                Some(true) => format!("émission dans {:.0} s", next + 1.0 - now),
                                Some(false) => format!("écoute ; prochain créneau dans {:.0} s", next - now),
                                None => format!("prochain créneau dans {:.0} s", next - now),
                            };
                            ui.label(crate::i18n::tr(t));
                            ui.ctx().request_repaint_after(Duration::from_millis(500));
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(RichText::new(crate::i18n::tr("La balise émet par la sortie audio et le niveau des modes numériques (fenêtre FT8 › Réglages) et passe le poste en mode données. Elle continue fenêtre fermée ; elle s'arrête d'elle-même si une émission FT8 est en cours. Réglez l'ALC à peine visible : un signal WSPR doit être propre. L'horloge du PC doit être juste à 1 s près.")).small().color(theme::MUTED()));
                    ui.add_space(6.0);
                    theme::section(ui, "Journal");
                    egui::ScrollArea::vertical().id_salt("wspr_log").max_height(180.0).stick_to_bottom(true).show(ui, |ui| {
                        for l in &self.wspr_ui.log {
                            ui.label(RichText::new(crate::i18n::tr(l)).monospace().small());
                        }
                    });
                } else if self.wspr_ui.tab == 2 {
                    self.wspr_rx_tab(ui, &mut s, home);
                } else {
                    self.wspr_map(ui, &call, home, &mut fetch);
                }
            });
        if s != before {
            s.save();
            *self.shared.settings.write().unwrap() = s;
        }
        if start {
            self.wspr_start();
        }
        if stop {
            self.wspr_stop();
        }
        if fetch {
            self.wspr_fetch();
        }
        self.wspr_ui.open = open;
    }

    fn wspr_rx_tab(&mut self, ui: &mut egui::Ui, s: &mut crate::settings::Settings, home: Option<(f64, f64)>) {
        ui.horizontal(|ui| {
            if self.wspr_ui.rx_on {
                if ui.button(crate::i18n::tr("⏹ Arrêter l'écoute")).clicked() {
                    self.wspr_ui.rx_on = false;
                    if self.wspr_ui.running {
                        self.wspr_stop();
                    }
                }
            } else if ui.add(theme::primary("▶ Écouter")).clicked() {
                if !self.wspr_ui.running {
                    if let Some(b) = wspr::BANDS.iter().find(|b| b.0 == s.wspr_band) {
                        self.shared.rig_cmd(crate::cat::RigCmd::Freq(b.1));
                    }
                    self.shared.rig_cmd(crate::cat::RigCmd::Mode("PKTUSB".into()));
                }
                self.wspr_ui.rx_on = true;
            }
            ui.label(crate::i18n::tr(format!("bande {}", s.wspr_band)));
            ui.separator();
            ui.checkbox(&mut s.wspr_upload, crate::i18n::tr("Envoyer mes réceptions à WSPRnet"));
        });
        let g = self.wspr_ui.rx_st.lock().unwrap();
        ui.horizontal_wrapped(|ui| {
            if self.wspr_ui.rx_on {
                let now = crate::txaudio::now_secs() + crate::dig::clock_offset();
                let next = wspr::next_slot(now, 0.0) + 115.0 - 120.0;
                let wait = if next > now { next - now } else { next + 120.0 - now };
                ui.label(RichText::new(crate::i18n::tr(&g.status)).color(theme::CYAN()));
                if g.decoding {
                    ui.spinner();
                    ui.label(crate::i18n::tr("décodage…"));
                } else {
                    ui.label(RichText::new(crate::i18n::tr(format!("prochain décodage dans {:.0} s", wait))).color(theme::MUTED()));
                }
                ui.ctx().request_repaint_after(Duration::from_secs(1));
                if !s.wf_enabled {
                    ui.colored_label(theme::RED(), crate::i18n::tr("(waterfall arrêté : rien n'est écouté)"));
                }
            } else {
                ui.label(RichText::new(crate::i18n::tr("Écoute arrêtée. La balise, quand elle tourne, écoute aussi entre ses émissions.")).color(theme::MUTED()));
            }
            if s.wspr_upload {
                ui.separator();
                match &g.upload_err {
                    Some(e) => ui.colored_label(theme::RED(), crate::i18n::tr(e.as_str())),
                    None => ui.label(RichText::new(crate::i18n::tr(format!("{} réceptions envoyées à WSPRnet", g.uploaded))).small().color(theme::MUTED())),
                };
            }
        });
        let stations: std::collections::BTreeSet<&str> = g.heard.iter().map(|h| h.call.as_str()).collect();
        ui.label(RichText::new(crate::i18n::tr(format!("{} décodages · {} stations", g.heard.len(), stations.len()))).strong());
        egui::ScrollArea::vertical().id_salt("wspr_rx").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("wspr_rx_g").striped(true).num_columns(8).spacing([14.0, 2.0]).show(ui, |ui| {
                for t in ["UTC", "Station", "Locator", "dB", "DT", "Hz", "Puissance", "km"] {
                    ui.label(RichText::new(crate::i18n::tr(t)).strong().small());
                }
                ui.end_row();
                for h in g.heard.iter().rev().take(500) {
                    let km = home.zip(crate::solar::grid_to_latlon(&h.grid)).map(|(a, b)| crate::aprs::dist_az(a, b).0);
                    ui.label(RichText::new(chrono::DateTime::from_timestamp(h.slot, 0).map(|d| d.format("%d/%m %H:%M").to_string()).unwrap_or_default()).monospace().small());
                    ui.label(RichText::new(&h.call).strong().small());
                    ui.label(RichText::new(&h.grid).small());
                    ui.label(RichText::new(h.snr.to_string()).small().color(snr_color(h.snr)));
                    ui.label(RichText::new(format!("{:.1}", h.dt).replace('.', crate::i18n::comma())).small());
                    ui.label(RichText::new(format!("{:.0}", h.audio_hz)).small());
                    ui.label(RichText::new(format!("{} dBm", h.dbm)).small());
                    ui.label(RichText::new(km.map(|k| format!("{:.0}", k)).unwrap_or_default()).small());
                    ui.end_row();
                }
            });
        });
    }

    fn wspr_map(&mut self, ui: &mut egui::Ui, call: &str, home: Option<(f64, f64)>, fetch: &mut bool) {
        let res = self.wspr_ui.spots.lock().unwrap().clone();
        let fetching = self.wspr_ui.fetching.load(Ordering::SeqCst);
        ui.horizontal(|ui| {
            let mut hm = self.wspr_ui.heard_me;
            ui.selectable_value(&mut hm, true, crate::i18n::tr(format!("Qui a entendu {call}")));
            ui.selectable_value(&mut hm, false, crate::i18n::tr(format!("Stations entendues par {call}")));
            if hm != self.wspr_ui.heard_me {
                self.wspr_ui.heard_me = hm;
                *fetch = true;
            }
            ui.separator();
            let mut h = self.wspr_ui.hours;
            egui::ComboBox::from_id_salt("wspr_hours").selected_text(crate::i18n::tr(format!("{h} h"))).width(70.0).show_ui(ui, |ui| {
                for x in [1, 3, 6, 12, 24, 48, 168] {
                    ui.selectable_value(&mut h, x, crate::i18n::tr(format!("{x} h")));
                }
            });
            if h != self.wspr_ui.hours {
                self.wspr_ui.hours = h;
                *fetch = true;
            }
            let bands: Vec<String> = {
                let mut v: Vec<String> = res.as_ref().and_then(|r| r.as_ref().ok()).map(|l| l.iter().map(|s| s.band.clone()).collect()).unwrap_or_default();
                v.sort_by_key(|b| wspr::BANDS.iter().position(|x| x.0 == b).unwrap_or(99));
                v.dedup();
                v
            };
            let lbl = if self.wspr_ui.band_filter.is_empty() { crate::i18n::tr("toutes bandes").to_string() } else { self.wspr_ui.band_filter.clone() };
            egui::ComboBox::from_id_salt("wspr_bf").selected_text(lbl).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.wspr_ui.band_filter, String::new(), crate::i18n::tr("toutes bandes"));
                for b in bands {
                    ui.selectable_value(&mut self.wspr_ui.band_filter, b.clone(), b);
                }
            });
            if ui.add_enabled(!fetching, egui::Button::new(crate::i18n::tr("⟳ Actualiser"))).clicked() {
                *fetch = true;
            }
            if fetching {
                ui.spinner();
            }
        });
        let list: Vec<Spot> = match &res {
            Some(Ok(v)) => v.iter().filter(|s| self.wspr_ui.band_filter.is_empty() || s.band == self.wspr_ui.band_filter).cloned().collect(),
            Some(Err(e)) => {
                ui.colored_label(theme::RED(), crate::i18n::tr(e.as_str()));
                vec![]
            }
            None => vec![],
        };
        let other = |s: &Spot| if self.wspr_ui.heard_me { (s.rx.clone(), s.rx_loc.clone()) } else { (s.tx.clone(), s.tx_loc.clone()) };
        // résumé
        if !list.is_empty() {
            let stations: std::collections::BTreeSet<String> = list.iter().map(|s| other(s).0).collect();
            let best = list.iter().max_by(|a, b| a.km.partial_cmp(&b.km).unwrap_or(std::cmp::Ordering::Equal)).unwrap();
            let countries: std::collections::BTreeSet<u32> = stations.iter().filter_map(|c| crate::dxcc::lookup(c).map(|e| e.dxcc)).collect();
            ui.label(RichText::new(crate::i18n::tr(format!(
                "{} reports · {} stations · {} pays · plus loin : {} à {} km ({} dB)",
                list.len(),
                stations.len(),
                countries.len(),
                other(best).0,
                best.km.round() as i64,
                best.snr
            )))
            .strong());
        } else if matches!(res, Some(Ok(_))) {
            ui.label(RichText::new(crate::i18n::tr("Aucun report sur cette période. Les reports arrivent sur WSPRnet quelques minutes après chaque émission.")).color(theme::MUTED()));
        }
        let h = 340.0;
        let (resp, painter) = ui.allocate_painter(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
        let r = resp.rect;
        if resp.hovered() {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            if dy != 0.0 {
                let before = Proj::new(r, self.wspr_ui.zoom, &mut self.wspr_ui.center);
                let hp = resp.hover_pos().unwrap_or(r.center());
                let ll = before.latlon(hp);
                self.wspr_ui.zoom = (self.wspr_ui.zoom * (dy / 300.0).exp()).clamp(1.0, 24.0);
                let after = Proj::new(r, self.wspr_ui.zoom, &mut self.wspr_ui.center);
                let ll2 = after.latlon(hp);
                self.wspr_ui.center.0 += ll.0 - ll2.0;
                self.wspr_ui.center.1 += ll.1 - ll2.1;
            }
        }
        if resp.dragged() {
            let p = Proj::new(r, self.wspr_ui.zoom, &mut self.wspr_ui.center);
            let d = resp.drag_delta();
            self.wspr_ui.center.1 -= (d.x / p.ww) as f64 * 360.0;
            self.wspr_ui.center.0 += (d.y / p.wh) as f64 * 180.0;
        }
        if resp.double_clicked() {
            self.wspr_ui.zoom = 1.0;
        }
        let pr = Proj::new(r, self.wspr_ui.zoom, &mut self.wspr_ui.center);
        let painter = painter.with_clip_rect(r);
        self.paint_base(&painter, &pr, r);
        let mut pts: Vec<(Pos2, usize)> = vec![];
        for (i, s) in list.iter().enumerate().rev() {
            let Some(p) = crate::solar::grid_to_latlon(&other(s).1) else { continue };
            if let Some(hm) = home {
                for seg in carte::split_dateline(&carte::great_circle(hm, p, 40)) {
                    let v: Vec<Pos2> = seg.iter().map(|&(la, lo)| pr.pos(la, lo)).collect();
                    if v.len() > 1 {
                        let [r_, g, b] = carte::band_rgb(&s.band);
                        painter.add(egui::Shape::line(v, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(r_, g, b, 70))));
                    }
                }
            }
            pts.push((pr.pos(p.0, p.1), i));
        }
        for &(c, i) in &pts {
            let s = &list[i];
            let rad = (4.0 + (s.snr + 30).clamp(0, 30) as f32 / 6.0).min(9.0);
            painter.circle(c, rad, snr_color(s.snr), Stroke::new(1.0_f32, Color32::from_black_alpha(180)));
        }
        if let Some(hm) = home {
            let c = pr.pos(hm.0, hm.1);
            painter.circle(c, 6.0, theme::CYAN(), Stroke::new(2.0_f32, Color32::WHITE));
        }
        // survol : la station la plus proche du pointeur
        if let Some(hp) = resp.hover_pos() {
            if let Some(&(c, i)) = pts.iter().min_by(|a, b| a.0.distance(hp).partial_cmp(&b.0.distance(hp)).unwrap_or(std::cmp::Ordering::Equal)) {
                if c.distance(hp) < 12.0 {
                    let s = &list[i];
                    let (who, loc) = other(s);
                    painter.circle_stroke(c, 11.0, Stroke::new(2.0_f32, Color32::WHITE));
                    resp.clone().on_hover_text(crate::i18n::tr(format!(
                        "{who} ({loc}) · {} · {} dB · {} km\n{} UTC · {:.6} MHz · {} dBm · dérive {}",
                        s.band,
                        s.snr,
                        s.km.round() as i64,
                        s.time.get(11..16).unwrap_or(""),
                        s.freq_mhz,
                        s.dbm,
                        s.drift
                    )));
                }
            }
        }
        // légende
        let mut y = r.bottom() - 14.0;
        for (t, c) in [("≥ −10 dB", -5), ("−11 à −18", -15), ("−19 à −24", -20), ("< −24 dB", -28)].iter().rev() {
            painter.circle(Pos2::new(r.left() + 12.0, y), 5.0, snr_color(*c), Stroke::NONE);
            painter.text(Pos2::new(r.left() + 22.0, y), egui::Align2::LEFT_CENTER, crate::i18n::tr(*t), egui::FontId::proportional(11.0), theme::TEXT());
            y -= 15.0;
        }
        // liste
        egui::ScrollArea::vertical().id_salt("wspr_list").max_height(130.0).show(ui, |ui| {
            egui::Grid::new("wspr_grid").striped(true).num_columns(7).spacing([14.0, 2.0]).show(ui, |ui| {
                for t in ["UTC", "Station", "Locator", "Bande", "dB", "km", "Puissance"] {
                    ui.label(RichText::new(crate::i18n::tr(t)).strong().small());
                }
                ui.end_row();
                for s in list.iter().take(300) {
                    let (who, loc) = other(s);
                    ui.label(RichText::new(s.time.get(5..16).unwrap_or("")).monospace().small());
                    ui.label(RichText::new(who).strong().small());
                    ui.label(RichText::new(loc).small());
                    ui.label(RichText::new(&s.band).small());
                    ui.label(RichText::new(s.snr.to_string()).small().color(snr_color(s.snr)));
                    ui.label(RichText::new((s.km.round() as i64).to_string()).small());
                    ui.label(RichText::new(format!("{} dBm", s.dbm)).small());
                    ui.end_row();
                }
            });
        });
        ui.label(RichText::new(crate::i18n::tr("Reports publiés sur WSPRnet, lus dans la base publique wspr.live, actualisés toutes les 5 minutes fenêtre ouverte. Pour apparaître dans « Stations entendues », il faut aussi envoyer vos réceptions à WSPRnet.")).small().color(theme::MUTED()));
    }
}
