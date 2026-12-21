//! Fenêtre APRS : carte des stations, liste, messages, journal des paquets et réglages.
use crate::aprs::{self, IsCfg, Msg, Station};
use crate::osm::OsmView;
use crate::theme;
use chrono::Utc;
use eframe::egui::{self, Color32, Pos2, RichText, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Carte,
    Stations,
    Messages,
    Journal,
    Reglages,
}

pub struct AprsUi {
    pub open: bool,
    tab: Tab,
    pub st: Arc<Mutex<aprs::State>>,
    is: Option<aprs::IsClient>,
    rf: Option<aprs::RfListener>,
    rf_was_on: bool,
    beacon_at: Option<Instant>,
    rf_queue: Vec<String>,
    rf_busy: Arc<AtomicBool>,
    rf_errs: Arc<Mutex<Vec<String>>>,
    rf_stop: Arc<AtomicBool>,
    next_id: u32,
    sel: Option<String>,
    map: OsmView,
    map_centered: bool,
    msg_to: String,
    msg_text: String,
    conv: Option<String>,
    filter: String,
    lat_txt: String,
    lon_txt: String,
}

impl Default for AprsUi {
    fn default() -> Self {
        AprsUi {
            open: false,
            tab: Tab::Carte,
            st: Default::default(),
            is: None,
            rf: None,
            rf_was_on: false,
            beacon_at: None,
            rf_queue: vec![],
            rf_busy: Default::default(),
            rf_errs: Default::default(),
            rf_stop: Default::default(),
            next_id: (Utc::now().timestamp() % 900) as u32 + 1,
            sel: None,
            map: OsmView::new(9, (46.5, 2.5)),
            map_centered: false,
            msg_to: String::new(),
            msg_text: String::new(),
            conv: None,
            filter: String::new(),
            lat_txt: String::new(),
            lon_txt: String::new(),
        }
    }
}

/// Couleur d'un point selon le genre de station
fn sym_color(s: (char, char)) -> Color32 {
    match s.1 {
        '>' | 'k' | 'u' | 'v' | 'j' | 'R' | 'U' | '<' | 'b' | '[' => Color32::from_rgb(40, 120, 230),
        '#' | '&' | 'r' => Color32::from_rgb(130, 60, 200),
        '_' => Color32::from_rgb(30, 160, 160),
        '-' | 'y' | ';' => Color32::from_rgb(40, 160, 70),
        'O' | '\'' | 'X' | 'S' => Color32::from_rgb(230, 140, 20),
        _ => Color32::from_rgb(90, 90, 90),
    }
}

fn ago(t: chrono::DateTime<Utc>) -> String {
    let s = (Utc::now() - t).num_seconds().max(0);
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min", s / 60)
    } else {
        format!("{} h {:02}", s / 3600, (s % 3600) / 60)
    }
}

impl super::App {
    /// Indicatif APRS (profil actif + SSID)
    fn aprs_me(&self) -> String {
        let s = self.shared.settings();
        let call = self.active_profile().map(|p| p.station_callsign.clone()).unwrap_or_default();
        if call.trim().is_empty() {
            return String::new();
        }
        aprs::my_call(&call, s.aprs_ssid)
    }

    /// Position émise : GPS, sinon position saisie, sinon centre du locator ; et son origine
    fn aprs_pos(&self) -> Option<((f64, f64), &'static str)> {
        if let Some(f) = self.shared.status.lock().unwrap().gps.clone() {
            return Some(((f.lat, f.lon), "GPS"));
        }
        let s = self.shared.settings();
        if let Some(p) = s.aprs_pos {
            return Some((p, "position saisie"));
        }
        self.carte_home().map(|p| (p, "centre du locator du profil"))
    }

    /// Envoie un champ d'information APRS ; `rf` : par la radio, sinon par Internet
    fn aprs_send(&mut self, info: &str, rf: bool) -> Result<(), String> {
        let me = self.aprs_me();
        if me.is_empty() {
            return Err("indicatif du profil actif vide".into());
        }
        if rf {
            if !self.shared.settings().aprs_rf_on {
                return Err("radio APRS non activée".into());
            }
            self.rf_queue_push(info.to_string());
        } else {
            let ok = self.aprs_ui.st.lock().unwrap().is_ok;
            let Some(c) = &self.aprs_ui.is else { return Err("pas connecté à APRS-IS".into()) };
            if !ok {
                return Err("APRS-IS : indicatif non vérifié, émission impossible".into());
            }
            let line = format!("{me}>{},TCPIP*:{info}", aprs::TOCALL);
            c.tx.send(line.clone()).map_err(|e| e.to_string())?;
            self.aprs_ui.st.lock().unwrap().log.push_back((Utc::now(), false, format!("→ {line}")));
        }
        Ok(())
    }

    fn rf_queue_push(&mut self, info: String) {
        if self.aprs_ui.rf_queue.len() < 20 {
            self.aprs_ui.rf_queue.push(info);
        }
    }

    /// Route d'un message : Internet si on y est connecté et vérifié, sinon la radio
    fn aprs_route_rf(&self) -> Option<bool> {
        let s = self.shared.settings();
        let is_ok = self.aprs_ui.is.is_some() && self.aprs_ui.st.lock().unwrap().is_ok;
        if is_ok {
            Some(false)
        } else if s.aprs_rf_on {
            Some(true)
        } else {
            None
        }
    }

    fn aprs_beacon_now(&mut self) {
        let s = self.shared.settings();
        let Some((p, _)) = self.aprs_pos() else {
            self.toast("APRS : position inconnue (GPS, position saisie ou locator du profil)");
            return;
        };
        let info = aprs::position_info(p.0, p.1, &s.aprs_symbol, &s.aprs_comment);
        let mut sent = false;
        if s.aprs_is_on && self.aprs_send(&info, false).is_ok() {
            sent = true;
        }
        if s.aprs_rf_on && self.aprs_send(&info, true).is_ok() {
            sent = true;
        }
        self.aprs_ui.beacon_at = Some(Instant::now());
        if !sent {
            self.toast("APRS : position non envoyée (ni Internet vérifié ni radio)");
        }
    }

    fn aprs_send_msg(&mut self, to: &str, text: &str) {
        let to = to.trim().to_uppercase();
        let text = text.trim().to_string();
        if to.is_empty() || text.is_empty() {
            return;
        }
        let Some(rf) = self.aprs_route_rf() else {
            self.toast("APRS : ni Internet (vérifié) ni radio : message non envoyé");
            return;
        };
        let id = self.aprs_ui.next_id.to_string();
        self.aprs_ui.next_id = self.aprs_ui.next_id % 999 + 1;
        let info = aprs::message_info(&to, &text, Some(&id));
        match self.aprs_send(&info, rf) {
            Ok(()) => {
                let me = self.aprs_me();
                self.aprs_ui.st.lock().unwrap().msgs.push(Msg {
                    at: Utc::now(),
                    from: me,
                    to: to.clone(),
                    text: text.chars().take(aprs::MSG_MAX).collect(),
                    id: Some(id),
                    out: true,
                    acked: false,
                    rejected: false,
                    tries: 1,
                    next_try: Some(Instant::now() + Duration::from_secs(30)),
                    rf,
                    read: true,
                });
            }
            Err(e) => self.toast(format!("APRS : {e}")),
        }
    }

    /// Appelé à chaque image : connexions, balise, accusés, répétitions, file d'émission radio
    pub(crate) fn aprs_tick(&mut self) {
        let s = self.shared.settings();
        let me = self.aprs_me();
        self.aprs_ui.st.lock().unwrap().me = me.clone();
        // APRS-IS
        let want = if s.aprs_is_on && !me.is_empty() {
            let filter = match self.aprs_pos() {
                Some((p, _)) => format!("r/{:.1}/{:.1}/{}", p.0, p.1, s.aprs_radius.clamp(5, 2000)),
                None => String::new(),
            };
            Some(IsCfg { server: s.aprs_is_server.trim().to_string(), call: me.clone(), pass: aprs::passcode(&me), filter })
        } else {
            None
        };
        if self.aprs_ui.is.as_ref().map(|c| &c.cfg) != want.as_ref() {
            self.aprs_ui.is = want.map(|c| aprs::is_start(c, self.aprs_ui.st.clone(), self.shared.ctx.clone()));
            if self.aprs_ui.is.is_none() {
                let mut g = self.aprs_ui.st.lock().unwrap();
                g.is_ok = false;
                g.is_status = "déconnecté".into();
            }
        }
        // radio
        if s.aprs_rf_on != self.aprs_ui.rf_was_on {
            self.aprs_ui.rf_was_on = s.aprs_rf_on;
            if s.aprs_rf_on {
                self.aprs_ui.rf = Some(aprs::rf_start(self.aprs_ui.st.clone(), self.shared.ctx.clone()));
                if s.aprs_tune {
                    self.shared.rig_cmd(crate::cat::RigCmd::Freq(s.aprs_freq));
                    self.shared.rig_cmd(crate::cat::RigCmd::Mode("PKTFM".into()));
                }
            } else {
                self.aprs_ui.rf = None;
                self.aprs_ui.rf_queue.clear();
            }
        }
        let errs: Vec<String> = std::mem::take(&mut *self.aprs_ui.rf_errs.lock().unwrap());
        for e in errs {
            self.toast(format!("APRS radio : {e}"));
        }
        // accusés de réception demandés par les fils, nouveaux messages
        let (out, news) = {
            let mut g = self.aprs_ui.st.lock().unwrap();
            (std::mem::take(&mut g.outbox), std::mem::take(&mut g.new_msgs))
        };
        for o in out {
            let rf = o.rf && s.aprs_rf_on;
            let _ = self.aprs_send(&o.info, rf);
        }
        for (from, t) in news {
            self.toast(format!("✉ APRS de {from} : {t}"));
        }
        // répétition des messages sans accusé (30 s, 60 s, 120 s, 240 s)
        let due: Vec<usize> = {
            let g = self.aprs_ui.st.lock().unwrap();
            g.msgs.iter().enumerate().filter(|(_, m)| m.out && !m.acked && !m.rejected && m.next_try.map(|t| t <= Instant::now()).unwrap_or(false)).map(|(i, _)| i).collect()
        };
        for i in due {
            let m = self.aprs_ui.st.lock().unwrap().msgs[i].clone();
            let next = if m.tries >= 5 {
                None
            } else {
                let info = aprs::message_info(&m.to, &m.text, m.id.as_deref());
                let _ = self.aprs_send(&info, m.rf);
                Some(Instant::now() + Duration::from_secs(30 << m.tries.min(4)))
            };
            let mut g = self.aprs_ui.st.lock().unwrap();
            if let Some(x) = g.msgs.get_mut(i) {
                x.tries += if next.is_some() { 1 } else { 0 };
                x.next_try = next;
            }
        }
        // essai : ONDELOG_APRS_MSG=INDICATIF:texte envoyé une fois, dès la connexion à APRS-IS
        static ESSAI: AtomicBool = AtomicBool::new(false);
        if self.aprs_ui.st.lock().unwrap().is_ok && !ESSAI.swap(true, Ordering::SeqCst) {
            if let Some((to, t)) = std::env::var("ONDELOG_APRS_MSG").ok().and_then(|v| v.split_once(':').map(|(a, b)| (a.to_string(), b.to_string()))) {
                self.aprs_send_msg(&to, &t);
            }
        }
        // balise
        if s.aprs_beacon && (s.aprs_is_on || s.aprs_rf_on) {
            let every = Duration::from_secs(60 * s.aprs_beacon_min.max(if s.aprs_rf_on { 10 } else { 5 }) as u64);
            // première balise 20 s après la mise en marche : le temps de se connecter
            match self.aprs_ui.beacon_at {
                None => self.aprs_ui.beacon_at = Some(Instant::now() - every + Duration::from_secs(20)),
                Some(t) if t.elapsed() >= every => self.aprs_beacon_now(),
                _ => {}
            }
            self.shared.ctx.request_repaint_after(Duration::from_secs(5));
        } else {
            self.aprs_ui.beacon_at = None;
        }
        // file d'émission radio : une trame à la fois, jamais pendant une autre émission
        if !self.aprs_ui.rf_queue.is_empty() && !self.aprs_ui.rf_busy.load(Ordering::SeqCst) {
            let other = self.dig_engine.as_ref().map(|e| e.st.lock().unwrap().transmitting).unwrap_or(false) || self.wspr_ui.tx.lock().unwrap().is_some();
            if !other {
                let info = self.aprs_ui.rf_queue.remove(0);
                let r = aprs::ui_frame(&me, &s.aprs_path, &info).and_then(|f| {
                    let rate = crate::txaudio::output_rate(&s.dig_out)?;
                    aprs::afsk_wave(&f, rate, s.aprs_txdelay)
                });
                match r {
                    Ok(wave) => {
                        self.aprs_ui.rf_busy.store(true, Ordering::SeqCst);
                        self.aprs_ui.rf_stop.store(false, Ordering::SeqCst);
                        let line = format!("→ {me}>{},{}:{info}", aprs::TOCALL, s.aprs_path);
                        self.aprs_ui.st.lock().unwrap().log.push_back((Utc::now(), true, line));
                        let (sh, busy, stop, errs) = (self.shared.clone(), self.aprs_ui.rf_busy.clone(), self.aprs_ui.rf_stop.clone(), self.aprs_ui.rf_errs.clone());
                        let (dev, level) = (s.dig_out.clone(), s.dig_level);
                        std::thread::spawn(move || {
                            // canal libre ? petite attente au hasard pour ne pas parler en même temps qu'un autre
                            std::thread::sleep(Duration::from_millis(rand::random::<u64>() % 800));
                            if let Err(e) = crate::txaudio::play_ex(&sh, wave, &dev, level, &stop, None, true) {
                                errs.lock().unwrap().push(e);
                            }
                            std::thread::sleep(Duration::from_millis(500));
                            busy.store(false, Ordering::SeqCst);
                            sh.ctx.request_repaint();
                        });
                    }
                    Err(e) => self.toast(format!("APRS radio : {e}")),
                }
            }
        }
    }

    /// Texte de la barre d'état (None : APRS arrêté)
    pub(crate) fn aprs_status(&self) -> Option<(String, bool)> {
        let s = self.shared.settings();
        if !s.aprs_is_on && !s.aprs_rf_on {
            return None;
        }
        let g = self.aprs_ui.st.lock().unwrap();
        let unread = g.msgs.iter().filter(|m| !m.out && !m.read).count();
        let mut t = String::from("APRS");
        if s.aprs_is_on {
            t.push_str(if g.is_ok { " · Internet ✓" } else { " · Internet …" });
        }
        if s.aprs_rf_on {
            t.push_str(if self.aprs_ui.rf_busy.load(Ordering::SeqCst) { " · radio : émission" } else { " · radio" });
        }
        if unread > 0 {
            t.push_str(&format!(" · ✉ {unread}"));
        }
        Some((t, unread > 0))
    }

    pub(crate) fn aprs_window(&mut self, ctx: &egui::Context) {
        if !self.aprs_ui.open {
            return;
        }
        let mut open = true;
        let mut s = self.shared.settings();
        let before = s.clone();
        let me = self.aprs_me();
        let pos = self.aprs_pos();
        if !self.aprs_ui.map_centered {
            if let Some((p, _)) = pos {
                self.aprs_ui.map.center = p;
            }
            self.aprs_ui.map_centered = true;
        }
        let mut send_msg: Option<(String, String)> = None;
        let mut beacon = false;
        let mut to_form: Option<String> = None;
        let unread = self.aprs_ui.st.lock().unwrap().msgs.iter().filter(|m| !m.out && !m.read).count();
        egui::Window::new(crate::i18n::tr("📡 APRS"))
            .id(egui::Id::new("aprs_win"))
            .open(&mut open)
            .default_size([940.0, 640.0])
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.set_min_height(520.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.aprs_ui.tab, Tab::Carte, crate::i18n::tr("Carte"));
                    ui.selectable_value(&mut self.aprs_ui.tab, Tab::Stations, crate::i18n::tr("Stations"));
                    let mt = if unread > 0 { crate::i18n::tr(format!("Messages ({unread})")) } else { crate::i18n::tr("Messages") };
                    ui.selectable_value(&mut self.aprs_ui.tab, Tab::Messages, mt);
                    ui.selectable_value(&mut self.aprs_ui.tab, Tab::Journal, crate::i18n::tr("Journal"));
                    ui.selectable_value(&mut self.aprs_ui.tab, Tab::Reglages, crate::i18n::tr("Réglages"));
                    ui.separator();
                    if ui.add_enabled(s.aprs_is_on || s.aprs_rf_on, egui::Button::new(crate::i18n::tr("📍 Envoyer ma position"))).clicked() {
                        beacon = true;
                    }
                });
                // état des liaisons
                {
                    let g = self.aprs_ui.st.lock().unwrap();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(if me.is_empty() { crate::i18n::tr("Indicatif : (profil sans indicatif)") } else { crate::i18n::tr(format!("Indicatif : {me}")) }).strong());
                        ui.separator();
                        if s.aprs_is_on {
                            let c = if g.is_ok { theme::GREEN() } else { theme::ORANGE() };
                            ui.colored_label(c, crate::i18n::tr(format!("Internet : {}", g.is_status)));
                        } else {
                            ui.label(RichText::new(crate::i18n::tr("Internet : arrêté")).color(theme::MUTED()));
                        }
                        ui.separator();
                        if s.aprs_rf_on {
                            let t = if self.aprs_ui.rf_busy.load(Ordering::SeqCst) { crate::i18n::tr("Radio : émission…") } else { crate::i18n::tr(format!("Radio : écoute sur {:.3} MHz, {} paquets reçus", s.aprs_freq, g.rf_heard).replace('.', crate::i18n::comma())) };
                            ui.colored_label(theme::CYAN(), t);
                            if !s.wf_enabled {
                                ui.colored_label(theme::RED(), crate::i18n::tr("(waterfall arrêté : rien n'est écouté)"));
                            }
                        } else {
                            ui.label(RichText::new(crate::i18n::tr("Radio : arrêtée")).color(theme::MUTED()));
                        }
                    });
                }
                ui.separator();
                match self.aprs_ui.tab {
                    Tab::Carte => self.aprs_map(ui, pos.map(|p| p.0), &mut send_msg, &mut to_form),
                    Tab::Stations => self.aprs_stations(ui, pos.map(|p| p.0), &mut to_form),
                    Tab::Messages => self.aprs_messages(ui, &me, &mut send_msg),
                    Tab::Journal => {
                        let g = self.aprs_ui.st.lock().unwrap();
                        egui::ScrollArea::vertical().id_salt("aprs_log").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                            for (t, rf, l) in g.log.iter() {
                                let c = if l.starts_with('→') { theme::ORANGE() } else if *rf { theme::CYAN() } else { theme::TEXT() };
                                ui.label(RichText::new(format!("{} {} {l}", t.format("%H:%M:%S"), if *rf { "RF " } else { "NET" })).monospace().small().color(c));
                            }
                        });
                    }
                    Tab::Reglages => self.aprs_settings(ui, &mut s, &me, pos),
                }
            });
        if s != before {
            s.save();
            *self.shared.settings.write().unwrap() = s;
        }
        if beacon {
            self.aprs_beacon_now();
        }
        if let Some((to, t)) = send_msg {
            self.aprs_send_msg(&to, &t);
        }
        if let Some(c) = to_form {
            self.form.q.call = c.split('-').next().unwrap_or(&c).to_string();
            self.form.focus_call = false;
        }
        self.aprs_ui.open = open;
    }

    fn aprs_list(&self, home: Option<(f64, f64)>) -> Vec<(Station, Option<(f64, f64)>)> {
        let g = self.aprs_ui.st.lock().unwrap();
        let f = self.aprs_ui.filter.trim().to_uppercase();
        let mut v: Vec<(Station, Option<(f64, f64)>)> = g
            .stations
            .values()
            .filter(|s| f.is_empty() || s.call.to_uppercase().contains(&f) || s.comment.to_uppercase().contains(&f))
            .map(|s| (s.clone(), home.map(|h| aprs::dist_az(h, (s.lat, s.lon)))))
            .collect();
        v.sort_by(|a, b| b.0.last.cmp(&a.0.last));
        v
    }

    fn aprs_station_card(&mut self, ui: &mut egui::Ui, st: &Station, da: Option<(f64, f64)>, send_msg: &mut Option<(String, String)>, to_form: &mut Option<String>) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&st.call).strong().size(16.0));
            ui.label(crate::i18n::tr(aprs::sym_name(st.sym)));
            if let Some(o) = &st.object_of {
                ui.label(RichText::new(crate::i18n::tr(format!("objet de {o}"))).color(theme::MUTED()));
            }
            if let Some((d, a)) = da {
                ui.label(format!("{} km · {:.0}°", (d * 10.0).round() / 10.0, a).replace('.', crate::i18n::comma()));
            }
            if let Some((c, sp)) = st.course_speed {
                ui.label(crate::i18n::tr(format!("cap {c}° · {sp} km/h")));
            }
            ui.label(RichText::new(crate::i18n::tr(format!("il y a {} · {} · {}", ago(st.last), if st.rf { "radio" } else { "Internet" }, st.path))).small().color(theme::MUTED()));
        });
        if !st.comment.is_empty() || !st.status.is_empty() {
            ui.label(RichText::new(format!("{} {}", st.comment, st.status)).italics());
        }
        ui.horizontal(|ui| {
            if st.object_of.is_none() {
                if ui.button(crate::i18n::tr("✉ Message")).clicked() {
                    self.aprs_ui.msg_to = st.call.clone();
                    self.aprs_ui.conv = Some(st.call.clone());
                    self.aprs_ui.tab = Tab::Messages;
                }
                if ui.button(crate::i18n::tr("📋 Dans la saisie")).on_hover_text(crate::i18n::tr("Mettre l'indicatif dans le formulaire de saisie du QSO")).clicked() {
                    *to_form = Some(st.call.clone());
                }
            }
            let _ = send_msg;
        });
    }

    fn aprs_map(&mut self, ui: &mut egui::Ui, home: Option<(f64, f64)>, send_msg: &mut Option<(String, String)>, to_form: &mut Option<String>) {
        let list = self.aprs_list(home);
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Filtre"));
            ui.add(egui::TextEdit::singleline(&mut self.aprs_ui.filter).desired_width(120.0));
            if ui.button(crate::i18n::tr("⌖ Centrer sur moi")).clicked() {
                if let Some(h) = home {
                    self.aprs_ui.map.center = h;
                }
            }
            ui.label(RichText::new(crate::i18n::tr(format!("{} stations · molette : zoom · glisser : déplacer", list.len()))).small().color(theme::MUTED()));
        });
        let card_h = if self.aprs_ui.sel.is_some() { 86.0 } else { 0.0 };
        let size = Vec2::new(ui.available_width(), (ui.available_height() - card_h - 6.0).max(200.0));
        let (resp, pr) = self.aprs_ui.map.show(ui, size);
        let painter = ui.painter().with_clip_rect(pr.rect);
        let mut pts: Vec<(Pos2, usize)> = vec![];
        for (i, (st, _)) in list.iter().enumerate().rev() {
            if st.track.len() > 1 {
                let mut v: Vec<Pos2> = st.track.iter().map(|&(a, b)| pr.pos(a, b)).collect();
                v.push(pr.pos(st.lat, st.lon));
                painter.add(egui::Shape::line(v, Stroke::new(2.0_f32, sym_color(st.sym).gamma_multiply(0.6))));
            }
            let c = pr.pos(st.lat, st.lon);
            if !pr.rect.expand(20.0).contains(c) {
                continue;
            }
            let age = (Utc::now() - st.last).num_minutes();
            let col = sym_color(st.sym).gamma_multiply(if age > 60 { 0.45 } else { 1.0 });
            painter.circle(c, 6.0, col, Stroke::new(1.5_f32, Color32::WHITE));
            if pr.m_per_px() < 400.0 || list.len() < 40 {
                painter.text(c + Vec2::new(8.0, 0.0), egui::Align2::LEFT_CENTER, &st.call, egui::FontId::proportional(11.0), Color32::from_gray(20));
            }
            pts.push((c, i));
        }
        if let Some(h) = home {
            let c = pr.pos(h.0, h.1);
            painter.circle(c, 7.0, Color32::from_rgb(220, 30, 20), Stroke::new(2.0_f32, Color32::WHITE));
        }
        let near = |p: Pos2| pts.iter().filter(|(c, _)| c.distance(p) < 12.0).min_by(|a, b| a.0.distance(p).partial_cmp(&b.0.distance(p)).unwrap_or(std::cmp::Ordering::Equal)).map(|x| x.1);
        if let Some(hp) = resp.hover_pos() {
            if let Some(i) = near(hp) {
                let (st, da) = &list[i];
                painter.circle_stroke(pr.pos(st.lat, st.lon), 10.0, Stroke::new(2.0_f32, Color32::BLACK));
                let d = da.map(|(d, a)| format!(" · {:.0} km · {a:.0}°", d)).unwrap_or_default();
                resp.clone().on_hover_text(crate::i18n::tr(format!("{} · {}{d}\n{}\nil y a {}", st.call, aprs::sym_name(st.sym), st.comment, ago(st.last))));
            }
        }
        if resp.clicked() {
            self.aprs_ui.sel = resp.interact_pointer_pos().and_then(near).map(|i| list[i].0.call.clone());
        }
        if let Some(sel) = self.aprs_ui.sel.clone() {
            if let Some((st, da)) = list.iter().find(|x| x.0.call == sel) {
                let (st, da) = (st.clone(), *da);
                self.aprs_station_card(ui, &st, da, send_msg, to_form);
            }
        }
    }

    fn aprs_stations(&mut self, ui: &mut egui::Ui, home: Option<(f64, f64)>, to_form: &mut Option<String>) {
        let list = self.aprs_list(home);
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Filtre"));
            ui.add(egui::TextEdit::singleline(&mut self.aprs_ui.filter).desired_width(120.0));
            ui.label(RichText::new(crate::i18n::tr(format!("{} stations", list.len()))).small().color(theme::MUTED()));
        });
        egui::ScrollArea::vertical().id_salt("aprs_st").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("aprs_st_g").striped(true).num_columns(8).spacing([12.0, 3.0]).show(ui, |ui| {
                for t in ["Indicatif", "Genre", "km", "Az", "Par", "Il y a", "Commentaire", ""] {
                    ui.label(RichText::new(crate::i18n::tr(t)).strong().small());
                }
                ui.end_row();
                for (st, da) in list.iter().take(500) {
                    if ui.add(egui::Label::new(RichText::new(&st.call).strong().color(sym_color(st.sym))).sense(egui::Sense::click())).on_hover_text(crate::i18n::tr("Voir sur la carte")).clicked() {
                        self.aprs_ui.sel = Some(st.call.clone());
                        self.aprs_ui.map.center = (st.lat, st.lon);
                        self.aprs_ui.tab = Tab::Carte;
                    }
                    ui.label(RichText::new(crate::i18n::tr(aprs::sym_name(st.sym))).small());
                    ui.label(da.map(|d| format!("{:.0}", d.0)).unwrap_or_default());
                    ui.label(da.map(|d| format!("{:.0}°", d.1)).unwrap_or_default());
                    ui.label(RichText::new(crate::i18n::tr(if st.rf { "radio" } else { "Internet" })).small());
                    ui.label(RichText::new(ago(st.last)).small());
                    let c: String = st.comment.chars().take(60).collect();
                    ui.label(RichText::new(c).small());
                    ui.horizontal(|ui| {
                        if st.object_of.is_none() {
                            if ui.small_button("✉").on_hover_text(crate::i18n::tr("Message")).clicked() {
                                self.aprs_ui.msg_to = st.call.clone();
                                self.aprs_ui.conv = Some(st.call.clone());
                                self.aprs_ui.tab = Tab::Messages;
                            }
                            if ui.small_button("📋").on_hover_text(crate::i18n::tr("Mettre l'indicatif dans le formulaire de saisie du QSO")).clicked() {
                                *to_form = Some(st.call.clone());
                            }
                        }
                    });
                    ui.end_row();
                }
            });
        });
    }

    fn aprs_messages(&mut self, ui: &mut egui::Ui, me: &str, send_msg: &mut Option<(String, String)>) {
        // correspondants, du plus récent au plus ancien
        let msgs: Vec<Msg> = self.aprs_ui.st.lock().unwrap().msgs.clone();
        let mut peers: Vec<(String, chrono::DateTime<Utc>, usize)> = vec![];
        for m in msgs.iter().rev() {
            let p = if m.out { m.to.clone() } else { m.from.clone() };
            if let Some(x) = peers.iter_mut().find(|x| x.0 == p) {
                if !m.out && !m.read {
                    x.2 += 1;
                }
            } else {
                peers.push((p, m.at, usize::from(!m.out && !m.read)));
            }
        }
        if self.aprs_ui.conv.is_none() {
            self.aprs_ui.conv = peers.first().map(|p| p.0.clone());
            if let Some(c) = &self.aprs_ui.conv {
                self.aprs_ui.msg_to = c.clone();
            }
        }
        let h = (ui.available_height() - 40.0).max(380.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(170.0);
                egui::ScrollArea::vertical().id_salt("aprs_peers").max_height(h).min_scrolled_height(h).show(ui, |ui| {
                    if peers.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("Aucun message pour l'instant.")).color(theme::MUTED()));
                    }
                    for (p, at, n) in &peers {
                        let t = if *n > 0 { format!("{p}  ✉{n}") } else { p.clone() };
                        let sel = self.aprs_ui.conv.as_deref() == Some(p.as_str());
                        if ui.selectable_label(sel, RichText::new(t).strong()).on_hover_text(at.format("%d/%m %H:%M UTC").to_string()).clicked() {
                            self.aprs_ui.conv = Some(p.clone());
                            self.aprs_ui.msg_to = p.clone();
                        }
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                let conv = self.aprs_ui.conv.clone().unwrap_or_default();
                egui::ScrollArea::vertical().id_salt("aprs_conv").max_height(h).min_scrolled_height(h).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    for m in msgs.iter().filter(|m| (m.out && m.to == conv) || (!m.out && m.from == conv)) {
                        let w = ui.available_width();
                        let layout = if m.out { egui::Layout::right_to_left(egui::Align::TOP) } else { egui::Layout::left_to_right(egui::Align::TOP) };
                        ui.allocate_ui_with_layout(Vec2::new(w, 0.0), layout, |ui| {
                            egui::Frame::new().fill(if m.out { theme::CYAN().gamma_multiply(0.25) } else { theme::PANEL() }).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                                ui.set_max_width(w * 0.7);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&m.text).size(14.0));
                                    let state = if !m.out {
                                        String::new()
                                    } else if m.acked {
                                        " · ✓ reçu".into()
                                    } else if m.rejected {
                                        " · ✗ refusé".into()
                                    } else if m.next_try.is_none() {
                                        " · pas d'accusé de réception".into()
                                    } else {
                                        format!(" · envoi {}/5…", m.tries)
                                    };
                                    ui.label(RichText::new(crate::i18n::tr(format!("{} UTC · {}{state}", m.at.format("%H:%M"), if m.rf { "radio" } else { "Internet" }))).small().color(theme::MUTED()));
                                });
                            });
                        });
                        ui.add_space(3.0);
                    }
                });
            });
        });
        // lus dès qu'ils sont affichés
        if let Some(c) = &self.aprs_ui.conv {
            for m in self.aprs_ui.st.lock().unwrap().msgs.iter_mut().filter(|m| !m.out && &m.from == c) {
                m.read = true;
            }
        }
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("À"));
            ui.add(egui::TextEdit::singleline(&mut self.aprs_ui.msg_to).desired_width(90.0).hint_text("F4XYZ-9"));
            let n = self.aprs_ui.msg_text.chars().count();
            let r = ui.add(egui::TextEdit::singleline(&mut self.aprs_ui.msg_text).desired_width(ui.available_width() - 150.0).char_limit(aprs::MSG_MAX).hint_text(crate::i18n::tr("Votre message (67 caractères au plus, sans accents)")));
            ui.label(RichText::new(format!("{n}/{}", aprs::MSG_MAX)).small().color(theme::MUTED()));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.add_enabled(!me.is_empty(), theme::primary("Envoyer")).clicked() || enter) && !self.aprs_ui.msg_text.trim().is_empty() && !self.aprs_ui.msg_to.trim().is_empty() {
                *send_msg = Some((self.aprs_ui.msg_to.clone(), self.aprs_ui.msg_text.clone()));
                self.aprs_ui.conv = Some(self.aprs_ui.msg_to.trim().to_uppercase());
                self.aprs_ui.msg_text.clear();
                r.request_focus();
            }
        });
    }

    fn aprs_settings(&mut self, ui: &mut egui::Ui, s: &mut crate::settings::Settings, me: &str, pos: Option<((f64, f64), &'static str)>) {
        egui::ScrollArea::vertical().id_salt("aprs_set").auto_shrink([false, false]).show(ui, |ui| {
            theme::section(ui, "Ma station");
            egui::Grid::new("aprs_g1").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("SSID"));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("aprs_ssid").selected_text(if s.aprs_ssid == 0 { crate::i18n::tr("aucun").to_string() } else { format!("-{}", s.aprs_ssid) }).show_ui(ui, |ui| {
                        for (n, t) in [(0u8, "aucun (station principale)"), (1, "-1"), (2, "-2"), (5, "-5 (téléphone, tablette)"), (6, "-6 (activité spéciale, satellite)"), (7, "-7 (portatif)"), (8, "-8 (bateau, camping-car)"), (9, "-9 (mobile)"), (10, "-10 (Internet)"), (15, "-15")] {
                            ui.selectable_value(&mut s.aprs_ssid, n, crate::i18n::tr(t));
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr(format!("→ {me} (indicatif du profil actif)"))).small().color(theme::MUTED()));
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Symbole"));
                let cur = aprs::MY_SYMBOLS.iter().find(|x| x.0 == s.aprs_symbol).map(|x| x.1).unwrap_or("autre");
                egui::ComboBox::from_id_salt("aprs_sym").selected_text(crate::i18n::tr(cur)).show_ui(ui, |ui| {
                    for (c, t) in aprs::MY_SYMBOLS {
                        ui.selectable_value(&mut s.aprs_symbol, c.to_string(), crate::i18n::tr(t));
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Commentaire"));
                ui.add(egui::TextEdit::singleline(&mut s.aprs_comment).char_limit(43).desired_width(300.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Position"));
                ui.vertical(|ui| {
                    match pos {
                        Some((p, src)) => ui.label(crate::i18n::tr(format!(
                            "{}° {} · {}° {} ({src})",
                            format!("{:.4}", p.0.abs()).replace('.', crate::i18n::comma()),
                            if p.0 >= 0.0 { "N" } else { "S" },
                            format!("{:.4}", p.1.abs()).replace('.', crate::i18n::comma()),
                            if p.1 >= 0.0 { "E" } else { "O" }
                        ))),
                        None => ui.colored_label(theme::RED(), crate::i18n::tr("inconnue : branchez un GPS, saisissez-la ou mettez un locator dans le profil")),
                    };
                    ui.horizontal(|ui| {
                        if self.aprs_ui.lat_txt.is_empty() {
                            if let Some(p) = s.aprs_pos {
                                self.aprs_ui.lat_txt = format!("{:.5}", p.0);
                                self.aprs_ui.lon_txt = format!("{:.5}", p.1);
                            }
                        }
                        ui.label(crate::i18n::tr("Latitude"));
                        ui.add(egui::TextEdit::singleline(&mut self.aprs_ui.lat_txt).desired_width(80.0).hint_text("48.85"));
                        ui.label(crate::i18n::tr("Longitude"));
                        ui.add(egui::TextEdit::singleline(&mut self.aprs_ui.lon_txt).desired_width(80.0).hint_text("2.35"));
                        let la = self.aprs_ui.lat_txt.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.abs() <= 90.0);
                        let lo = self.aprs_ui.lon_txt.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.abs() <= 180.0);
                        if ui.add_enabled(la.is_some() && lo.is_some(), egui::Button::new(crate::i18n::tr("Utiliser"))).clicked() {
                            s.aprs_pos = Some((la.unwrap_or(0.0), lo.unwrap_or(0.0)));
                        }
                        if s.aprs_pos.is_some() && ui.button(crate::i18n::tr("Revenir au locator")).clicked() {
                            s.aprs_pos = None;
                            self.aprs_ui.lat_txt.clear();
                            self.aprs_ui.lon_txt.clear();
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr("Le GPS (Station › GPS), s'il donne une position, passe avant tout le reste.")).small().color(theme::MUTED()));
                });
                ui.end_row();
            });
            theme::section(ui, "Par Internet (APRS-IS)");
            egui::Grid::new("aprs_g2").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.checkbox(&mut s.aprs_is_on, crate::i18n::tr("Se connecter au réseau APRS-IS"));
                ui.end_row();
                ui.label(crate::i18n::tr("Serveur"));
                ui.add(egui::TextEdit::singleline(&mut s.aprs_is_server).desired_width(220.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Stations autour de moi"));
                ui.add(egui::DragValue::new(&mut s.aprs_radius).range(5..=2000).suffix(" km"));
                ui.end_row();
                ui.label(crate::i18n::tr("Mot de passe"));
                ui.label(RichText::new(crate::i18n::tr(format!("{} (calculé à partir de l'indicatif)", if me.is_empty() { 0 } else { aprs::passcode(me) }))).color(theme::MUTED()));
                ui.end_row();
            });
            theme::section(ui, "Par la radio (AFSK 1200 bauds)");
            egui::Grid::new("aprs_g3").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.checkbox(&mut s.aprs_rf_on, crate::i18n::tr("Écouter et émettre par le poste"));
                ui.end_row();
                ui.label(crate::i18n::tr("Fréquence"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut s.aprs_freq).range(28.0..=440.0).speed(0.001).fixed_decimals(3).suffix(" MHz"));
                    ui.checkbox(&mut s.aprs_tune, crate::i18n::tr("régler le poste (FM données) à la mise en marche"));
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Chemin"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut s.aprs_path).desired_width(160.0));
                    ui.label(RichText::new(crate::i18n::tr("WIDE1-1,WIDE2-1 en fixe ou en mobile ; vide = direct seulement")).small().color(theme::MUTED()));
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Délai d'émission"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut s.aprs_txdelay).range(50..=1000).suffix(" ms"));
                    ui.label(RichText::new(crate::i18n::tr("temps laissé au poste pour passer en émission avant les données")).small().color(theme::MUTED()));
                });
                ui.end_row();
            });
            ui.label(RichText::new(crate::i18n::tr("La radio utilise l'entrée audio du waterfall pour écouter et la sortie audio et le niveau des modes numériques (fenêtre FT8 › Réglages) pour émettre, avec le PTT par CAT. Le waterfall doit être en marche. Niveau : la déviation doit rester autour de 3 kHz, ne poussez pas le niveau.")).small().color(theme::MUTED()));
            theme::section(ui, "Balise de position");
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.aprs_beacon, crate::i18n::tr("Envoyer ma position toutes les"));
                ui.add(egui::DragValue::new(&mut s.aprs_beacon_min).range(5..=120).suffix(" min"));
                ui.label(RichText::new(crate::i18n::tr("(10 minutes au moins par la radio ; 30 minutes conseillées pour une station fixe)")).small().color(theme::MUTED()));
            });
        });
    }
}
