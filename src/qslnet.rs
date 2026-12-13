//! QSL en ligne : envoi à LoTW (par TQSL), eQSL et Club Log, et téléchargement des confirmations LoTW / eQSL.
//! Les échanges réseau tournent dans un fil à part ; le résultat revient par `Job`.
use crate::db::Qso;
use crate::settings::Settings;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Lotw,
    Eqsl,
    Clublog,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Service::Lotw => "LoTW",
            Service::Eqsl => "eQSL",
            Service::Clublog => "Club Log",
        }
    }
    /// champs ADIF « envoyé » (statut, date)
    pub fn sent_fields(self) -> (&'static str, &'static str) {
        match self {
            Service::Lotw => ("LOTW_QSL_SENT", "LOTW_QSLSDATE"),
            Service::Eqsl => ("EQSL_QSL_SENT", "EQSL_QSLSDATE"),
            Service::Clublog => ("CLUBLOG_QSO_UPLOAD_STATUS", "CLUBLOG_QSO_UPLOAD_DATE"),
        }
    }
}

pub enum Outcome {
    /// envoi réussi de ces QSO (uuid)
    Sent(Service, Vec<String>, String),
    /// confirmations téléchargées
    Confirmations(Service, Vec<BTreeMap<String, String>>, String),
    Error(Service, String),
}

/// Travail en cours et résultats à appliquer
#[derive(Clone, Default)]
pub struct Job {
    pub running: Arc<Mutex<Option<String>>>,
    pub done: Arc<Mutex<Vec<Outcome>>>,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(120))
        .user_agent(crate::lookup::AGENT)
        .build()
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// Corps multipart/form-data : champs texte + un fichier
fn multipart(fields: &[(&str, &str)], file_field: &str, file_name: &str, data: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!("----OndeLog{}", chrono::Utc::now().timestamp_micros());
    let mut b = vec![];
    for (k, v) in fields {
        b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    b.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
    );
    b.extend_from_slice(data);
    b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), b)
}

fn post_multipart(url: &str, fields: &[(&str, &str)], file_field: &str, adif: &str) -> Result<String, String> {
    let (ct, body) = multipart(fields, file_field, "ondelog.adi", adif.as_bytes());
    match agent().post(url).set("Content-Type", &ct).send_bytes(&body) {
        Ok(r) => r.into_string().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, r)) => Err(format!("{code} {}", r.into_string().unwrap_or_default().trim())),
        Err(e) => Err(e.to_string()),
    }
}

fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' => {
                tag = false;
                out.push(' ');
            }
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Réponse d'eQSL à un envoi : « Result: 3 out of 3 records added », ou l'erreur
pub fn eqsl_result(html: &str) -> Result<String, String> {
    let t = strip_html(html);
    if let Some(p) = t.find("Result:") {
        let r = t[p..].chars().take(120).collect::<String>();
        let r = r.split(" Warning").next().unwrap_or(&r).trim().to_string();
        if t.contains("Error:") && r.contains(" 0 out of") {
            let e = t[t.find("Error:").unwrap()..].chars().take(160).collect::<String>();
            return Err(e);
        }
        return Ok(r);
    }
    if let Some(p) = t.find("Error:") {
        return Err(t[p..].chars().take(160).collect());
    }
    Err("réponse inattendue d'eQSL".into())
}

pub fn eqsl_upload(cfg: &Settings, adif: &str) -> Result<String, String> {
    if cfg.eqsl_user.trim().is_empty() {
        return Err("identifiant eQSL non renseigné (Paramètres › QSL en ligne)".into());
    }
    let html = post_multipart(
        "https://www.eqsl.cc/qslcard/ImportADIF.cfm",
        &[("EQSL_USER", cfg.eqsl_user.trim()), ("EQSL_PSWD", &cfg.eqsl_password)],
        "Filename",
        adif,
    )?;
    eqsl_result(&html)
}

/// Lien du fichier ADIF dans la page DownloadInBox d'eQSL
pub fn eqsl_link(html: &str) -> Option<String> {
    let l = html.to_lowercase();
    let p = l.find(".adi\"")?;
    let start = l[..p].rfind('"')? + 1;
    let path = html[start..p + 4].replace('\\', "/");
    let path = path.trim_start_matches("..").trim_start_matches('/').to_string();
    Some(if path.starts_with("http") { path } else { format!("https://www.eqsl.cc/{path}") })
}

pub fn eqsl_download(cfg: &Settings, since: &str) -> Result<Vec<BTreeMap<String, String>>, String> {
    if cfg.eqsl_user.trim().is_empty() {
        return Err("identifiant eQSL non renseigné (Paramètres › QSL en ligne)".into());
    }
    let mut url = format!(
        "https://www.eqsl.cc/qslcard/DownloadInBox.cfm?UserName={}&Password={}&ConfirmedOnly=1",
        enc(cfg.eqsl_user.trim()),
        enc(&cfg.eqsl_password)
    );
    if !since.is_empty() {
        url.push_str(&format!("&RcvdSince={}", since.replace('-', "")));
    }
    if !cfg.eqsl_nick.trim().is_empty() {
        url.push_str(&format!("&QTHNickname={}", enc(cfg.eqsl_nick.trim())));
    }
    let a = agent();
    let html = a.get(&url).call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())?;
    let Some(link) = eqsl_link(&html) else {
        let t = strip_html(&html);
        if t.contains("You have no log entries") || t.contains("no QSLs") {
            return Ok(vec![]);
        }
        return Err(t.find("Error:").map(|p| t[p..].chars().take(160).collect()).unwrap_or_else(|| "réponse inattendue d'eQSL".into()));
    };
    let adi = a.get(&link).call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())?;
    Ok(crate::adif::parse(&adi))
}

pub fn lotw_download(cfg: &Settings, since: &str) -> Result<Vec<BTreeMap<String, String>>, String> {
    if cfg.lotw_user.trim().is_empty() {
        return Err("identifiant LoTW non renseigné (Paramètres › QSL en ligne)".into());
    }
    let mut url = format!(
        "https://lotw.arrl.org/lotwuser/lotwreport.adi?login={}&password={}&qso_query=1&qso_qsl=yes&qso_qsldetail=yes",
        enc(cfg.lotw_user.trim()),
        enc(&cfg.lotw_password)
    );
    if !since.is_empty() {
        url.push_str(&format!("&qso_qslsince={since}"));
    }
    let txt = agent().get(&url).call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())?;
    if !txt.to_uppercase().contains("<EOH>") {
        return Err(if txt.to_lowercase().contains("password") {
            "identifiant ou mot de passe LoTW refusé".into()
        } else {
            "réponse inattendue de LoTW".into()
        });
    }
    Ok(crate::adif::parse(&txt))
}

/// Envoi à LoTW : TQSL signe et envoie le fichier (ligne de commande, sans fenêtre)
pub fn lotw_upload(cfg: &Settings, adif: &str) -> Result<String, String> {
    let tqsl = if cfg.tqsl_path.trim().is_empty() { default_tqsl() } else { cfg.tqsl_path.trim().to_string() };
    if cfg.tqsl_location.trim().is_empty() {
        return Err("lieu de station TQSL non renseigné (Paramètres › QSL en ligne)".into());
    }
    let f = std::env::temp_dir().join(format!("ondelog-lotw-{}.adi", chrono::Utc::now().timestamp()));
    std::fs::write(&f, adif).map_err(|e| e.to_string())?;
    let out = std::process::Command::new(&tqsl)
        .args(["-q", "-d", "-u", "-a", "compliant", "-x", "-l", cfg.tqsl_location.trim()])
        .arg(&f)
        .output();
    let _ = std::fs::remove_file(&f);
    let out = out.map_err(|e| format!("TQSL introuvable ({tqsl}) : {e}. Installez TQSL ou indiquez son chemin."))?;
    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
    match out.status.code().unwrap_or(-1) {
        0 => Ok("signé et envoyé par TQSL".into()),
        8 => Ok("envoyé ; certains QSO étaient déjà envoyés ou hors des dates du certificat".into()),
        9 => Ok("tous ces QSO étaient déjà envoyés".into()),
        1 => Err("annulé dans TQSL".into()),
        2 => Err(format!("refusé par LoTW : {msg}")),
        4 => Err(format!("erreur TQSL (certificat, lieu de station ?) : {msg}")),
        5 => Err("fichier illisible pour TQSL".into()),
        6 | 7 => Err(format!("envoi impossible (réseau ?) : {msg}")),
        c => Err(format!("TQSL a répondu {c} : {msg}")),
    }
}

pub fn default_tqsl() -> String {
    if cfg!(windows) {
        for p in [r"C:\Program Files (x86)\TrustedQSL\tqsl.exe", r"C:\Program Files\TrustedQSL\tqsl.exe"] {
            if std::path::Path::new(p).exists() {
                return p.into();
            }
        }
        r"C:\Program Files (x86)\TrustedQSL\tqsl.exe".into()
    } else {
        "tqsl".into()
    }
}

/// Club Log : nouvelle API (jeton « cl_… » créé dans Settings › API), envoi d'un fichier ADIF
pub fn clublog_upload(cfg: &Settings, adif: &str) -> Result<String, String> {
    let token = cfg.clublog_token.trim();
    let call = cfg.clublog_call.trim().to_uppercase();
    if token.is_empty() || call.is_empty() {
        return Err("jeton ou indicatif Club Log non renseigné (Paramètres › QSL en ligne)".into());
    }
    let ua = format!("OndeLog/{} ({call})", crate::updater::VERSION);
    let a = ureq::AgentBuilder::new().timeout(Duration::from_secs(120)).user_agent(&ua).build();
    let (ct, body) = multipart(&[], "file", "ondelog.adi", adif.as_bytes());
    let url = format!("https://clublog.org/api/v1/logs/{call}/uploads");
    let res = a
        .post(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Content-Type", &ct)
        .send_bytes(&body);
    let j: serde_json::Value = match res {
        Ok(r) => serde_json::from_str(&r.into_string().unwrap_or_default()).unwrap_or_default(),
        Err(ureq::Error::Status(code, r)) => {
            let j: serde_json::Value = serde_json::from_str(&r.into_string().unwrap_or_default()).unwrap_or_default();
            let m = j["message"].as_str().unwrap_or("").to_string();
            return Err(match code {
                401 => "jeton Club Log refusé (vérifiez-le dans Settings › API)".into(),
                403 => format!("l'indicatif {call} n'est pas sur ce compte Club Log"),
                409 => "ce fichier a déjà été envoyé ces 3 derniers jours".into(),
                429 => "trop de demandes, réessayez dans quelques minutes".into(),
                c => format!("Club Log a répondu {c} {m}"),
            });
        }
        Err(e) => return Err(e.to_string()),
    };
    // l'import se fait en file d'attente : on suit son avancement un moment
    let id = j["upload_id"].as_str().map(|s| s.to_string()).or_else(|| j["upload_id"].as_i64().map(|n| n.to_string()));
    let Some(id) = id else {
        return Ok("fichier reçu par Club Log".into());
    };
    for _ in 0..12 {
        std::thread::sleep(Duration::from_secs(5));
        let r = a
            .get(&format!("https://clublog.org/api/v1/logs/{call}/uploads/{id}"))
            .set("Authorization", &format!("Bearer {token}"))
            .call();
        if let Ok(r) = r {
            let v: serde_json::Value = serde_json::from_str(&r.into_string().unwrap_or_default()).unwrap_or_default();
            if v["status"].as_str() == Some("finished") {
                return Ok("fichier importé par Club Log".into());
            }
        }
    }
    Ok("fichier reçu par Club Log, import en cours chez eux".into())
}

/// Lance un envoi en arrière-plan
pub fn start_upload(job: &Job, svc: Service, cfg: Settings, qsos: Vec<Qso>, ctx: eframe::egui::Context) {
    let job = job.clone();
    *job.running.lock().unwrap() = Some(format!("Envoi de {} QSO à {}…", qsos.len(), svc.name()));
    std::thread::spawn(move || {
        let adif = crate::adif::export(&qsos);
        let r = match svc {
            Service::Lotw => lotw_upload(&cfg, &adif),
            Service::Eqsl => eqsl_upload(&cfg, &adif),
            Service::Clublog => clublog_upload(&cfg, &adif),
        };
        let o = match r {
            Ok(m) => Outcome::Sent(svc, qsos.iter().map(|q| q.uuid.clone()).collect(), m),
            Err(e) => Outcome::Error(svc, e),
        };
        job.done.lock().unwrap().push(o);
        *job.running.lock().unwrap() = None;
        ctx.request_repaint();
    });
}

/// Lance le téléchargement des confirmations
pub fn start_download(job: &Job, svc: Service, cfg: Settings, ctx: eframe::egui::Context) {
    let job = job.clone();
    *job.running.lock().unwrap() = Some(format!("Téléchargement des confirmations {}…", svc.name()));
    std::thread::spawn(move || {
        let r = match svc {
            Service::Lotw => lotw_download(&cfg, &cfg.lotw_since),
            _ => eqsl_download(&cfg, &cfg.eqsl_since),
        };
        let o = match r {
            Ok(v) => {
                let n = v.len();
                Outcome::Confirmations(svc, v, format!("{n} confirmations reçues"))
            }
            Err(e) => Outcome::Error(svc, e),
        };
        job.done.lock().unwrap().push(o);
        *job.running.lock().unwrap() = None;
        ctx.request_repaint();
    });
}

fn minutes(date: &str, time: &str) -> Option<i64> {
    let d = date.replace('-', "");
    let t = time.replace(':', "");
    let dt = chrono::NaiveDateTime::parse_from_str(&format!("{d}{:0<6}", t.get(..6).unwrap_or(&t)), "%Y%m%d%H%M%S").ok()?;
    Some(dt.and_utc().timestamp() / 60)
}

/// Retrouve dans le carnet le QSO confirmé : même indicatif et bande, heure à 30 min près, mode identique de préférence
pub fn find_match<'a>(qsos: &'a [Qso], rec: &BTreeMap<String, String>) -> Option<&'a Qso> {
    let g = |k: &str| rec.get(k).map(|s| s.trim()).unwrap_or("");
    let call = g("CALL").to_uppercase();
    let band = g("BAND").to_lowercase();
    let t = minutes(g("QSO_DATE"), g("TIME_ON"))?;
    let mode = if g("SUBMODE").is_empty() { g("MODE").to_uppercase() } else { g("SUBMODE").to_uppercase() };
    let mut best: Option<(&Qso, i64)> = None;
    for q in qsos.iter().filter(|q| !q.deleted && q.call.eq_ignore_ascii_case(&call)) {
        if !band.is_empty() && !q.band.eq_ignore_ascii_case(&band) {
            continue;
        }
        let (d, tm) = q.start.split_once(' ').unwrap_or((&q.start, ""));
        let Some(m) = minutes(d, tm) else { continue };
        let mut diff = (m - t).abs();
        if diff > 30 {
            continue;
        }
        let same = q.mode.eq_ignore_ascii_case(&mode) || (q.mode == "SSB" && (mode == "USB" || mode == "LSB"));
        if !same {
            diff += 60;
        }
        if best.map(|b| diff < b.1).unwrap_or(true) {
            best = Some((q, diff));
        }
    }
    best.map(|b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reponses_et_rapprochement() {
        assert_eq!(
            eqsl_result("<html><body>Result: 3 out of 3 records added<BR>Warning: ...</body></html>").unwrap(),
            "Result: 3 out of 3 records added"
        );
        assert!(eqsl_result("<b>Error: No match on eQSL_User/eQSL_Pswd</b>").is_err());
        assert_eq!(
            eqsl_link(r#"<A HREF="..\downloadedfiles\f4jcf123.adi">.ADI file</A>"#).unwrap(),
            "https://www.eqsl.cc/downloadedfiles/f4jcf123.adi"
        );
        let qsos = vec![
            Qso { uuid: "a".into(), call: "DL1ABC".into(), start: "2026-05-01 10:00:00".into(), band: "20m".into(), mode: "SSB".into(), ..Default::default() },
            Qso { uuid: "b".into(), call: "DL1ABC".into(), start: "2026-05-01 10:10:00".into(), band: "20m".into(), mode: "FT8".into(), ..Default::default() },
        ];
        let rec = |t: &str, m: &str| -> BTreeMap<String, String> {
            [("CALL", "dl1abc"), ("BAND", "20M"), ("QSO_DATE", "20260501"), ("TIME_ON", t), ("MODE", m)]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert_eq!(find_match(&qsos, &rec("1001", "SSB")).unwrap().uuid, "a");
        assert_eq!(find_match(&qsos, &rec("1002", "FT8")).unwrap().uuid, "b");
        assert_eq!(find_match(&qsos, &rec("1003", "USB")).unwrap().uuid, "a");
        assert!(find_match(&qsos, &rec("1200", "SSB")).is_none());
        let (ct, b) = multipart(&[("a", "1")], "file", "x.adi", b"<eoh>");
        assert!(ct.starts_with("multipart/form-data; boundary="));
        assert!(String::from_utf8(b).unwrap().contains("name=\"file\"; filename=\"x.adi\""));
    }
}

// ---------------------------------------------------------------------------------------------
// Interface : menu QSL, application des résultats, onglet des Paramètres
// ---------------------------------------------------------------------------------------------
use crate::theme;
use eframe::egui::{self, RichText};

fn ex<'a>(q: &'a Qso, k: &str) -> &'a str {
    q.extra.get(k).map(|s| s.as_str()).unwrap_or("")
}

impl super::App {
    /// Entrées du menu QSL
    pub(crate) fn qslnet_menu(&mut self, ui: &mut egui::Ui) {
        let busy = self.qslnet.running.lock().unwrap().clone();
        if let Some(b) = &busy {
            ui.label(RichText::new(crate::i18n::tr(b)).color(theme::CYAN()));
        }
        let targets = self.targets();
        for svc in [Service::Lotw, Service::Eqsl, Service::Clublog] {
            let (sf, _) = svc.sent_fields();
            let todo: Vec<Qso> = targets.iter().filter(|q| ex(q, sf) != "Y").cloned().collect();
            let label = match svc {
                Service::Lotw => format!("Envoyer à LoTW par TQSL ({} QSO non envoyés)…", todo.len()),
                _ => format!("Envoyer à {} ({} QSO non envoyés)", svc.name(), todo.len()),
            };
            if ui
                .add_enabled(busy.is_none() && !todo.is_empty(), egui::Button::new(crate::i18n::tr(label)))
                .on_hover_text(crate::i18n::tr("QSO de la sélection (ou de la vue) pas encore marqués envoyés à ce service. Ils seront marqués envoyés si l'envoi réussit."))
                .clicked()
            {
                ui.close_menu();
                start_upload(&self.qslnet, svc, self.shared.settings(), todo, ui.ctx().clone());
            }
        }
        for svc in [Service::Lotw, Service::Eqsl] {
            if ui
                .add_enabled(busy.is_none(), egui::Button::new(crate::i18n::tr(format!("Télécharger les confirmations {}", svc.name()))))
                .on_hover_text(crate::i18n::tr("Marque « reçue » les QSO confirmés, depuis le dernier téléchargement"))
                .clicked()
            {
                ui.close_menu();
                start_download(&self.qslnet, svc, self.shared.settings(), ui.ctx().clone());
            }
        }
    }

    /// Applique les résultats des envois et téléchargements
    pub(crate) fn qslnet_poll(&mut self) {
        let done: Vec<Outcome> = std::mem::take(&mut *self.qslnet.done.lock().unwrap());
        for o in done {
            match o {
                Outcome::Error(svc, e) => self.toast(format!("{} : {e}", svc.name())),
                Outcome::Sent(svc, uuids, msg) => {
                    let (sf, sd) = svc.sent_fields();
                    let set: std::collections::HashSet<String> = uuids.into_iter().collect();
                    let today = chrono::Utc::now().format("%Y%m%d").to_string();
                    let list: Vec<Qso> = self.qsos.iter().filter(|q| set.contains(&q.uuid)).cloned().collect();
                    let n = self.save_changes(list, |q| {
                        q.extra.insert(sf.into(), "Y".into());
                        q.extra.insert(sd.into(), today.clone());
                    });
                    self.toast(format!("{} : {msg} · {n} QSO marqués envoyés", svc.name()));
                }
                Outcome::Confirmations(svc, recs, msg) => {
                    let (rf, rd) = match svc {
                        Service::Lotw => ("LOTW_QSL_RCVD", "LOTW_QSLRDATE"),
                        _ => ("EQSL_QSL_RCVD", "EQSL_QSLRDATE"),
                    };
                    let today = chrono::Utc::now().format("%Y%m%d").to_string();
                    let mut hits: Vec<(Qso, String)> = vec![];
                    let mut unknown = 0;
                    for r in &recs {
                        match find_match(&self.qsos, r) {
                            Some(q) if ex(q, rf) != "Y" => {
                                let date = r.get("QSLRDATE").or(r.get("RCVD_DATE")).cloned().unwrap_or_else(|| today.clone());
                                hits.push((q.clone(), date));
                            }
                            Some(_) => {}
                            None => unknown += 1,
                        }
                    }
                    let dates: std::collections::HashMap<String, String> = hits.iter().map(|(q, d)| (q.uuid.clone(), d.clone())).collect();
                    let n = self.save_changes(hits.into_iter().map(|x| x.0).collect(), |q| {
                        q.extra.insert(rf.into(), "Y".into());
                        q.extra.insert(rd.into(), dates.get(&q.uuid).cloned().unwrap_or_default());
                    });
                    let mut ns = self.shared.settings();
                    let since = chrono::Utc::now().format("%Y-%m-%d").to_string();
                    match svc {
                        Service::Lotw => ns.lotw_since = since,
                        _ => ns.eqsl_since = since,
                    }
                    ns.save();
                    *self.shared.settings.write().unwrap() = ns;
                    let mut t = format!("{} : {msg}, {n} QSO marqués reçus", svc.name());
                    if unknown > 0 {
                        t.push_str(&format!(", {unknown} introuvables dans le carnet"));
                    }
                    self.toast(t);
                }
            }
        }
    }

    fn save_changes(&mut self, list: Vec<Qso>, f: impl Fn(&mut Qso)) -> usize {
        let dev = self.device_id();
        let _ = self.db.conn.execute_batch("BEGIN");
        let n = list.len();
        for mut q in list {
            f(&mut q);
            let _ = self.db.save_local(&mut q, &dev);
        }
        let _ = self.db.conn.execute_batch("COMMIT");
        if n > 0 {
            self.local_changed();
        }
        n
    }
}

/// Onglet « QSL en ligne » des Paramètres
pub fn settings_tab(ui: &mut egui::Ui, s: &mut Settings) {
    egui::ScrollArea::vertical().id_salt("qslnet_set").max_height(390.0).show(ui, |ui| settings_inner(ui, s));
}

fn settings_inner(ui: &mut egui::Ui, s: &mut Settings) {
    let pw = |ui: &mut egui::Ui, v: &mut String| {
        ui.add_sized([220.0, 22.0], egui::TextEdit::singleline(v).password(true));
    };
    let tx = |ui: &mut egui::Ui, v: &mut String, hint: &str| {
        ui.add_sized([220.0, 22.0], egui::TextEdit::singleline(v).hint_text(RichText::new(crate::i18n::tr(hint)).italics().color(egui::Color32::from_gray(110))));
    };
    theme::section(ui, "LoTW (ARRL)");
    egui::Grid::new("q_lotw").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Identifiant LoTW"));
        tx(ui, &mut s.lotw_user, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Mot de passe LoTW"));
        pw(ui, &mut s.lotw_password);
        ui.end_row();
        ui.label(crate::i18n::tr("TQSL"));
        ui.horizontal(|ui| {
            tx(ui, &mut s.tqsl_path, &default_tqsl());
            if ui.button("…").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_file() {
                    s.tqsl_path = p.display().to_string();
                }
            }
        });
        ui.end_row();
        ui.label(crate::i18n::tr("Lieu de station TQSL"));
        tx(ui, &mut s.tqsl_location, "nom exact du lieu dans TQSL");
        ui.end_row();
    });
    ui.label(RichText::new(crate::i18n::tr("L'envoi passe par TQSL (gratuit, ARRL) avec votre certificat : créez d'abord dans TQSL un « lieu de station » (Station › Add Station Location) et recopiez son nom exact ici : sans lui, l'envoi est refusé. Le mot de passe LoTW (site web) sert à télécharger les confirmations.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    theme::section(ui, "eQSL");
    egui::Grid::new("q_eqsl").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Identifiant eQSL"));
        tx(ui, &mut s.eqsl_user, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Mot de passe eQSL"));
        pw(ui, &mut s.eqsl_password);
        ui.end_row();
        ui.label(crate::i18n::tr("Surnom du QTH"));
        tx(ui, &mut s.eqsl_nick, "facultatif, si plusieurs QTH");
        ui.end_row();
    });
    ui.add_space(6.0);
    theme::section(ui, "Club Log");
    egui::Grid::new("q_cl").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Indicatif du log"));
        tx(ui, &mut s.clublog_call, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Jeton (token)"));
        pw(ui, &mut s.clublog_token);
        ui.end_row();
    });
    ui.label(RichText::new(crate::i18n::tr("Sur clublog.org : Settings › API › Tokens, tapez « OndeLog » dans Label puis Create token, et collez ici le jeton (il commence par cl_). Ni e-mail ni mot de passe ne sont nécessaires.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::tr(format!(
            "Derniers téléchargements : LoTW {}, eQSL {}",
            if s.lotw_since.is_empty() { "jamais" } else { &s.lotw_since },
            if s.eqsl_since.is_empty() { "jamais" } else { &s.eqsl_since }
        ))).small().color(theme::MUTED()));
        if ui.small_button(crate::i18n::tr("Tout retélécharger")).on_hover_text(crate::i18n::tr("Le prochain téléchargement reprendra toutes les confirmations")).clicked() {
            s.lotw_since.clear();
            s.eqsl_since.clear();
        }
    });
}
