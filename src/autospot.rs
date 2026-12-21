//! Auto-spot : pendant une activation POTA, SOTA ou WWFF, OndeLog annonce la station sur le réseau de spots du
//! programme au premier QSO, puis à chaque changement de fréquence (plus de 1 kHz) ou de mode. Un spot est une
//! seule petite requête (moins de 2 ko) : rien n'est envoyé entre deux QSO, la connexion du téléphone suffit.
//!
//! - POTA : POST https://api.pota.app/spot (sans compte)
//! - SOTA : POST https://api-db2.sota.org.uk/api/spots, avec le compte SOTA (jeton SSO sso.sota.org.uk)
//! - WWFF : cluster Spotline spots.wwff.co:7300 (commande DX, connexion avec l'indicatif)
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};

use crate::db::{Operation, Qso};
use crate::shared::Shared;
use crate::theme;

const POTA_URL: &str = "https://api.pota.app/spot";
const SOTA_URL: &str = "https://api-db2.sota.org.uk/api/spots";
const SOTA_SSO: &str = "https://sso.sota.org.uk/auth/realms/SOTA/protocol/openid-connect/token";
const WWFF_CLUSTER: &str = "spots.wwff.co:7300";
/// délai minimal entre deux spots d'une même activation (évite une rafale pendant qu'on cherche une fréquence)
const MIN_GAP: Duration = Duration::from_secs(20);

/// Programmes qui ont un réseau de spots pris en charge
pub const PROGRAMS: &[&str] = &["POTA", "SOTA", "WWFF"];

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub program: String,
    /// références de l'activation (la première est annoncée, les autres dans le commentaire)
    pub refs: Vec<String>,
    pub activator: String,
    pub khz: f64,
    pub mode: String,
    pub comment: String,
    /// QRT : fin d'activation
    pub qrt: bool,
}

#[derive(Default)]
pub struct AutoSpot {
    /// dernier spot envoyé par opération : (kHz, mode, quand)
    last: HashMap<String, (f64, String, Instant)>,
    /// journal des derniers envois (affiché dans la fenêtre)
    pub log: Arc<Mutex<Vec<String>>>,
    sota_token: Arc<Mutex<Option<(String, String, Instant)>>>,
    pub open: bool,
    /// spots en attente du réseau, avec l'heure (ms Unix) où ils ont été faits
    pub queue: Arc<Mutex<Vec<(Spot, i64)>>>,
}

/// Un spot plus vieux que ça n'est plus envoyé : il annoncerait une station partie ailleurs
pub const QUEUE_MAX_MS: i64 = 30 * 60 * 1000;

/// Met un spot en file d'attente ; il remplace un spot plus ancien de la même activation
pub fn enqueue(q: &mut Vec<(Spot, i64)>, s: Spot, now_ms: i64) {
    q.retain(|(o, _)| !(o.program == s.program && o.activator == s.activator && o.refs.first() == s.refs.first()));
    q.push((s, now_ms));
}

/// Mode annoncé : POTA et WWFF prennent le mode ADIF, SOTA une liste courte
fn spot_mode(program: &str, mode: &str) -> String {
    let m = mode.to_uppercase();
    let ssb = matches!(m.as_str(), "SSB" | "USB" | "LSB");
    match program {
        "SOTA" => match m.as_str() {
            _ if ssb => "SSB".into(),
            "CW" | "FM" | "AM" => m,
            "DSTAR" | "DMR" | "C4FM" | "DIGITALVOICE" => "DV".into(),
            _ => "Data".into(),
        },
        _ if ssb => "SSB".into(),
        _ => m,
    }
}

/// Faut-il annoncer ce QSO ? (premier QSO, QSY de plus de 1 kHz ou autre mode, et pas plus d'un spot / 2 min)
pub fn should_spot(last: Option<&(f64, String, Instant)>, khz: f64, mode: &str, now: Instant) -> bool {
    match last {
        None => true,
        Some((f, m, t)) => {
            let moved = (f - khz).abs() > 1.0 || m != mode;
            moved && now.duration_since(*t) > MIN_GAP
        }
    }
}

impl AutoSpot {
    /// Après un QSO de l'activation : spot si c'est le premier ou si la fréquence ou le mode a changé
    pub fn after_qso(&mut self, sh: &Arc<Shared>, op: &Operation, q: &Qso) {
        let cfg = sh.settings();
        if !cfg.autospot_on || !PROGRAMS.contains(&op.program.as_str()) || q.freq <= 0.0 {
            return;
        }
        let khz = (q.freq * 1000.0 * 10.0).round() / 10.0;
        let mode = spot_mode(&op.program, &q.mode);
        let now = Instant::now();
        if !should_spot(self.last.get(&op.uuid), khz, &mode, now) {
            return;
        }
        self.last.insert(op.uuid.clone(), (khz, mode.clone(), now));
        let s = self.make(op, khz, &mode, false, &cfg.autospot_comment);
        self.send(sh, s);
    }

    pub fn make(&self, op: &Operation, khz: f64, mode: &str, qrt: bool, comment: &str) -> Spot {
        let refs: Vec<String> = op.refs.split(',').map(|r| r.trim().to_uppercase()).filter(|r| !r.is_empty()).collect();
        let mut c = comment.trim().to_string();
        if refs.len() > 1 {
            c = format!("{} {}-fer: {}", c, refs.len(), refs.join(" ")).trim().to_string();
        }
        if qrt {
            c = format!("QRT {c}").trim().to_string();
        }
        Spot {
            program: op.program.clone(),
            refs,
            activator: op.station_callsign.trim().to_uppercase(),
            khz,
            mode: spot_mode(&op.program, mode),
            comment: c,
            qrt,
        }
    }

    /// Envoi dans un fil (le réseau peut être lent en portable) ; le résultat va dans le journal
    pub fn send(&self, sh: &Arc<Shared>, s: Spot) {
        if !crate::netstate::online() {
            enqueue(&mut self.queue.lock().unwrap(), s.clone(), chrono::Utc::now().timestamp_millis());
            let mut l = self.log.lock().unwrap();
            l.insert(0, format!("{} UTC · spot {} en attente du réseau", chrono::Utc::now().format("%H:%M"), s.program));
            l.truncate(20);
            return;
        }
        let sh = sh.clone();
        let log = self.log.clone();
        let tok = self.sota_token.clone();
        let queue = self.queue.clone();
        std::thread::spawn(move || {
            let r = match s.program.as_str() {
                "POTA" => post_pota(&s),
                "SOTA" => post_sota(&sh, &s, &tok),
                "WWFF" => post_wwff(&s),
                p => Err(format!("{p} : pas de réseau de spots")),
            };
            let line = match r {
                Ok(()) => format!(
                    "{} UTC · spot {} {} {} kHz {} envoyé",
                    chrono::Utc::now().format("%H:%M"),
                    s.program,
                    s.refs.first().cloned().unwrap_or_default(),
                    fmt_khz(s.khz),
                    s.mode
                ),
                Err(e) if e.starts_with("pas de réseau") => {
                    enqueue(&mut queue.lock().unwrap(), s.clone(), chrono::Utc::now().timestamp_millis());
                    crate::netstate::set(false);
                    format!("{} UTC · spot {} en attente du réseau ({e})", chrono::Utc::now().format("%H:%M"), s.program)
                }
                Err(e) => format!("{} UTC · spot {} non envoyé : {e}", chrono::Utc::now().format("%H:%M"), s.program),
            };
            let mut l = log.lock().unwrap();
            l.insert(0, line);
            l.truncate(20);
            drop(l);
            sh.ctx.request_repaint();
        });
    }
}

impl AutoSpot {
    /// Réseau revenu : envoie les spots en attente encore utiles, abandonne les trop vieux
    pub fn flush(&self, sh: &Arc<Shared>) {
        if !crate::netstate::online() {
            return;
        }
        let todo: Vec<(Spot, i64)> = std::mem::take(&mut *self.queue.lock().unwrap());
        let now = chrono::Utc::now().timestamp_millis();
        for (s, t) in todo {
            if now - t > QUEUE_MAX_MS {
                let mut l = self.log.lock().unwrap();
                l.insert(0, format!("{} UTC · spot {} abandonné : fait il y a plus de 30 min", chrono::Utc::now().format("%H:%M"), s.program));
                l.truncate(20);
            } else {
                self.send(sh, s);
            }
        }
    }
}

pub fn fmt_khz(k: f64) -> String {
    if k.fract().abs() < 0.05 {
        format!("{k:.0}")
    } else {
        format!("{k:.1}")
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent(&format!("OndeLog/{}", env!("CARGO_PKG_VERSION")))
        .build()
}

fn http_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, r) => {
            let body = r.into_string().unwrap_or_default();
            format!("refusé ({code}) {}", body.chars().take(120).collect::<String>())
        }
        ureq::Error::Transport(t) => format!("pas de réseau ({})", t.kind()),
    }
}

fn check_spot(s: &Spot) -> Result<(), String> {
    if s.activator.is_empty() {
        return Err("indicatif de l'activation vide".into());
    }
    if s.refs.is_empty() {
        return Err("aucune référence dans l'activation".into());
    }
    Ok(())
}

fn post_pota(s: &Spot) -> Result<(), String> {
    check_spot(s)?;
    let body = serde_json::json!({
        "activator": s.activator,
        "spotter": s.activator,
        "frequency": fmt_khz(s.khz),
        "reference": s.refs[0],
        "mode": s.mode,
        "source": "OndeLog",
        "comments": s.comment,
    });
    agent()
        .post(&std::env::var("ONDELOG_POTA_URL").unwrap_or_else(|_| POTA_URL.to_string()))
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
        .map(|_| ())
        .map_err(http_err)
}

/// Jeton SOTA (valable quelques minutes) : redemandé au SSO quand il a expiré
fn sota_token(sh: &Shared, cache: &Mutex<Option<(String, String, Instant)>>) -> Result<(String, String), String> {
    if let Some((a, i, until)) = cache.lock().unwrap().clone() {
        if Instant::now() < until {
            return Ok((a, i));
        }
    }
    let cfg = sh.settings();
    if cfg.sota_user.trim().is_empty() || cfg.sota_pass.is_empty() {
        return Err("compte SOTA à indiquer (Opération › Auto-spot)".into());
    }
    let r = agent()
        .post(SOTA_SSO)
        .send_form(&[
            ("client_id", "sotawatch"),
            ("grant_type", "password"),
            ("scope", "openid"),
            ("username", cfg.sota_user.trim()),
            ("password", &cfg.sota_pass),
        ])
        .map_err(|e| match e {
            ureq::Error::Status(401, _) | ureq::Error::Status(400, _) => "compte SOTA refusé (identifiant ou mot de passe)".to_string(),
            e => http_err(e),
        })?;
    let v: serde_json::Value = serde_json::from_str(&r.into_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let access = v["access_token"].as_str().unwrap_or("").to_string();
    let id = v["id_token"].as_str().unwrap_or("").to_string();
    if access.is_empty() {
        return Err("réponse du SSO SOTA sans jeton".into());
    }
    let life = v["expires_in"].as_u64().unwrap_or(300).saturating_sub(30);
    *cache.lock().unwrap() = Some((access.clone(), id.clone(), Instant::now() + Duration::from_secs(life)));
    Ok((access, id))
}

fn post_sota(sh: &Shared, s: &Spot, cache: &Mutex<Option<(String, String, Instant)>>) -> Result<(), String> {
    check_spot(s)?;
    let Some((assoc, summit)) = s.refs[0].split_once('/') else {
        return Err(format!("référence SOTA incomplète : {} (ex. F/AM-001)", s.refs[0]));
    };
    let (access, id) = sota_token(sh, cache)?;
    let body = serde_json::json!({
        "associationCode": assoc,
        "summitCode": summit,
        "activatorCallsign": s.activator,
        "callsign": s.activator,
        "frequency": format!("{:.4}", s.khz / 1000.0),
        "mode": s.mode,
        "comments": s.comment,
        "type": if s.qrt { "QRT" } else { "NORMAL" },
    });
    let r = agent()
        .post(SOTA_URL)
        .set("Authorization", &format!("bearer {access}"))
        .set("id_token", &id)
        .set("Content-Type", "application/json")
        .send_string(&body.to_string());
    if let Err(ureq::Error::Status(401, _)) = r {
        *cache.lock().unwrap() = None; // jeton périmé : on le redemandera
    }
    r.map(|_| ()).map_err(http_err)
}

/// WWFF : connexion au cluster Spotline avec l'indicatif, une commande DX, puis déconnexion
fn post_wwff(s: &Spot) -> Result<(), String> {
    check_spot(s)?;
    let addr = std::net::ToSocketAddrs::to_socket_addrs(WWFF_CLUSTER)
        .map_err(|e| format!("pas de réseau : cluster WWFF introuvable ({e})"))?
        .next()
        .ok_or("cluster WWFF introuvable")?;
    let st = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| format!("pas de réseau : cluster WWFF injoignable ({e})"))?;
    let _ = st.set_read_timeout(Some(Duration::from_secs(10)));
    let mut w = st.try_clone().map_err(|e| e.to_string())?;
    let mut r = BufReader::new(st);
    // invite de connexion (« login: », « call: »…)
    let mut buf = Vec::new();
    let t0 = Instant::now();
    let mut byte = [0u8; 1];
    while t0.elapsed() < Duration::from_secs(10) {
        match std::io::Read::read(r.get_mut(), &mut byte) {
            Ok(1) => {
                buf.push(byte[0]);
                let t = String::from_utf8_lossy(&buf).to_lowercase();
                if t.trim_end().ends_with(':') || t.ends_with('>') {
                    break;
                }
            }
            _ => break,
        }
    }
    let base = s.activator.split('/').max_by_key(|p| p.len()).unwrap_or(&s.activator).to_string();
    w.write_all(format!("{base}\r\n").as_bytes()).map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(1500));
    let line = format!("DX {} {} {} {} {}\r\n", fmt_khz(s.khz), s.activator, s.refs[0], s.mode, s.comment);
    w.write_all(line.trim_end().as_bytes()).map_err(|e| e.to_string())?;
    w.write_all(b"\r\n").map_err(|e| e.to_string())?;
    // lecture brève de la réponse pour détecter un refus
    let mut answer = String::new();
    let t1 = Instant::now();
    while t1.elapsed() < Duration::from_secs(3) {
        let mut l = String::new();
        match r.read_line(&mut l) {
            Ok(0) | Err(_) => break,
            Ok(_) => answer.push_str(&l),
        }
    }
    let _ = w.write_all(b"bye\r\n");
    let low = answer.to_lowercase();
    if low.contains("not allowed") || low.contains("error") || low.contains("invalid") {
        return Err(format!("refusé par le cluster : {}", answer.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim()));
    }
    Ok(())
}

impl super::App {
    /// Appelé après l'enregistrement d'un nouveau QSO
    pub(crate) fn autospot_qso(&mut self, q: &Qso) {
        if let Some(op) = self.active_op().cloned() {
            let sh = self.shared.clone();
            self.autospot.after_qso(&sh, &op, q);
        }
    }

    pub(crate) fn autospot_window(&mut self, ctx: &egui::Context) {
        if !self.autospot.open {
            return;
        }
        let mut open = true;
        let mut s = self.shared.settings();
        let before = (s.autospot_on, s.autospot_comment.clone(), s.sota_user.clone(), s.sota_pass.clone());
        let op = self.active_op().cloned();
        let rig = self.shared.status.lock().unwrap().rig.clone();
        let mut send_now: Option<bool> = None;
        egui::Window::new(crate::i18n::tr("📣 Auto-spot (POTA, SOTA, WWFF)"))
            .id(egui::Id::new("autospot_win"))
            .open(&mut open)
            .default_width(520.0)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.checkbox(&mut s.autospot_on, RichText::new(crate::i18n::tr("Annoncer mon activation automatiquement")).strong());
                ui.label(
                    RichText::new(crate::i18n::tr("Au premier QSO de l'activation, puis à chaque changement de fréquence (plus de 1 kHz) ou de mode. Un spot = une petite requête, rien n'est envoyé entre deux QSO."))
                        .small()
                        .color(theme::MUTED()),
                );
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Commentaire"));
                    ui.add(egui::TextEdit::singleline(&mut s.autospot_comment).hint_text(crate::i18n::tr("ex. QRP 5 W, antenne verticale")).desired_width(300.0));
                });
                ui.separator();
                theme::section(ui, "Activation en cours");
                match &op {
                    Some(o) if PROGRAMS.contains(&o.program.as_str()) => {
                        ui.label(RichText::new(format!("{} {} — {}", o.program, o.refs, o.station_callsign.to_uppercase())).strong());
                        ui.horizontal(|ui| {
                            let ok = rig.is_some();
                            if ui.add_enabled(ok, egui::Button::new(crate::i18n::tr("📣 Spotter maintenant"))).clicked() {
                                send_now = Some(false);
                            }
                            if ui.add_enabled(ok, egui::Button::new(crate::i18n::tr("QRT (fin d'activation)"))).clicked() {
                                send_now = Some(true);
                            }
                            if !ok {
                                ui.label(RichText::new(crate::i18n::tr("(poste non connecté : fréquence inconnue)")).small().color(theme::MUTED()));
                            }
                        });
                    }
                    Some(o) => {
                        ui.label(RichText::new(crate::i18n::tr(format!("Le programme {} n'a pas de réseau de spots pris en charge (POTA, SOTA, WWFF).", o.program))).color(theme::MUTED()));
                    }
                    None => {
                        ui.label(RichText::new(crate::i18n::tr("Aucune activation en cours (menu Opération).")).color(theme::MUTED()));
                    }
                }
                ui.separator();
                theme::section(ui, "Compte SOTA (pour SOTAwatch)");
                egui::Grid::new("sota_acc").num_columns(2).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Identifiant"));
                    ui.add(egui::TextEdit::singleline(&mut s.sota_user).desired_width(200.0));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Mot de passe"));
                    ui.add(egui::TextEdit::singleline(&mut s.sota_pass).password(true).desired_width(200.0));
                    ui.end_row();
                });
                ui.label(
                    RichText::new(crate::i18n::tr("POTA : aucun compte nécessaire. WWFF : envoyé au cluster Spotline avec votre indicatif."))
                        .small()
                        .color(theme::MUTED()),
                );
                ui.separator();
                theme::section(ui, "Derniers envois");
                let log = self.autospot.log.lock().unwrap().clone();
                if log.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("Aucun spot envoyé pendant cette session.")).color(theme::MUTED()));
                }
                for l in log.iter().take(8) {
                    let col = if l.contains("non envoyé") { theme::RED() } else { theme::TEXT() };
                    ui.label(RichText::new(crate::i18n::tr(l)).small().color(col));
                }
            });
        if (s.autospot_on, s.autospot_comment.clone(), s.sota_user.clone(), s.sota_pass.clone()) != before {
            s.save();
            *self.shared.settings.write().unwrap() = s.clone();
        }
        if let (Some(qrt), Some(o), Some(r)) = (send_now, op, rig) {
            let mode = crate::bands::hamlib_mode(&r.mode).to_string();
            let khz = (r.freq * 1000.0 * 10.0).round() / 10.0;
            let sp = self.autospot.make(&o, khz, &mode, qrt, &s.autospot_comment);
            self.autospot.last.insert(o.uuid.clone(), (khz, sp.mode.clone(), Instant::now()));
            let sh = self.shared.clone();
            self.autospot.send(&sh, sp);
        }
        if !open {
            self.autospot.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_attente() {
        let sp = |r: &str, k: f64| Spot { program: "POTA".into(), refs: vec![r.into()], activator: "F4JCF".into(), khz: k, mode: "SSB".into(), comment: String::new(), qrt: false };
        let mut q = vec![];
        enqueue(&mut q, sp("FR-0001", 7150.0), 1);
        enqueue(&mut q, sp("FR-0002", 7150.0), 2);
        enqueue(&mut q, sp("FR-0001", 14250.0), 3);
        assert_eq!(q.len(), 2);
        assert!(q.iter().any(|(s, t)| s.refs[0] == "FR-0001" && s.khz == 14250.0 && *t == 3));
    }

    #[test]
    fn quand_spotter() {
        let t = Instant::now();
        assert!(should_spot(None, 14285.0, "SSB", t));
        let last = (14285.0, "SSB".to_string(), t);
        // même fréquence : pas de nouveau spot
        assert!(!should_spot(Some(&last), 14285.5, "SSB", t + Duration::from_secs(600)));
        // QSY juste après le dernier spot : attente de 20 s
        assert!(!should_spot(Some(&last), 7144.0, "SSB", t + Duration::from_secs(5)));
        assert!(should_spot(Some(&last), 7144.0, "SSB", t + Duration::from_secs(30)));
        assert!(should_spot(Some(&last), 14285.0, "CW", t + Duration::from_secs(30)));
        assert_eq!(spot_mode("SOTA", "FT8"), "Data");
        assert_eq!(spot_mode("POTA", "USB"), "SSB");
        assert_eq!(fmt_khz(14285.0), "14285");
        assert_eq!(fmt_khz(14074.5), "14074.5");
    }
}
