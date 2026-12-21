//! QSL en ligne : envoi à LoTW (par TQSL), eQSL et Club Log, et téléchargement des confirmations LoTW / eQSL.
//! Les échanges réseau tournent dans un fil à part ; le résultat revient par `Job`.
use crate::db::Qso;
use crate::settings::Settings;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    Lotw,
    Eqsl,
    Clublog,
    Qrz,
    Hrdlog,
}

pub const ALL: [Service; 5] = [Service::Qrz, Service::Lotw, Service::Eqsl, Service::Clublog, Service::Hrdlog];

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Service::Lotw => "LoTW",
            Service::Eqsl => "eQSL",
            Service::Clublog => "Club Log",
            Service::Qrz => "QRZ Logbook",
            Service::Hrdlog => "HRDLog.net",
        }
    }
    /// champs ADIF « envoyé » (statut, date)
    pub fn sent_fields(self) -> (&'static str, &'static str) {
        match self {
            Service::Lotw => ("LOTW_QSL_SENT", "LOTW_QSLSDATE"),
            Service::Eqsl => ("EQSL_QSL_SENT", "EQSL_QSLSDATE"),
            Service::Clublog => ("CLUBLOG_QSO_UPLOAD_STATUS", "CLUBLOG_QSO_UPLOAD_DATE"),
            Service::Qrz => ("QRZCOM_QSO_UPLOAD_STATUS", "QRZCOM_QSO_UPLOAD_DATE"),
            Service::Hrdlog => ("HRDLOG_QSO_UPLOAD_STATUS", "HRDLOG_QSO_UPLOAD_DATE"),
        }
    }
    /// clé de `Settings::auto_since`
    pub fn key(self) -> &'static str {
        match self {
            Service::Lotw => "lotw",
            Service::Eqsl => "eqsl",
            Service::Clublog => "clublog",
            Service::Qrz => "qrz",
            Service::Hrdlog => "hrdlog",
        }
    }
    /// envoi automatique activé sur ce PC
    pub fn auto(self, s: &Settings) -> bool {
        match self {
            Service::Lotw => s.auto_lotw,
            Service::Eqsl => s.auto_eqsl,
            Service::Clublog => s.auto_clublog,
            Service::Qrz => s.auto_qrz,
            Service::Hrdlog => s.auto_hrdlog,
        }
    }
    fn auto_mut(self, s: &mut Settings) -> &mut bool {
        match self {
            Service::Lotw => &mut s.auto_lotw,
            Service::Eqsl => &mut s.auto_eqsl,
            Service::Clublog => &mut s.auto_clublog,
            Service::Qrz => &mut s.auto_qrz,
            Service::Hrdlog => &mut s.auto_hrdlog,
        }
    }
    /// réglages minimaux présents pour ce service
    pub fn configured(self, s: &Settings) -> bool {
        match self {
            Service::Lotw => !s.tqsl_location.trim().is_empty(),
            Service::Eqsl => !s.eqsl_user.trim().is_empty() && !s.eqsl_password.is_empty(),
            Service::Clublog => !s.clublog_token.trim().is_empty() && !s.clublog_call.trim().is_empty(),
            Service::Qrz => !s.qrz_logbook_key.trim().is_empty(),
            Service::Hrdlog => !s.hrdlog_call.trim().is_empty() && !s.hrdlog_code.trim().is_empty(),
        }
    }
}

pub enum Outcome {
    /// envoi réussi de ces QSO (uuid) ; si la liste est partielle, le message dit pourquoi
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

/// Erreur réseau à montrer à l'écran, sans l'adresse demandée : LoTW et eQSL y mettent l'identifiant et le mot de passe
pub fn net_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(c, _) => format!("le serveur a répondu {c}"),
        ureq::Error::Transport(t) => match t.message() {
            Some(m) => format!("{} ({m})", t.kind()),
            None => t.kind().to_string(),
        },
    }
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
        Err(e) => Err(net_err(e)),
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
    let html = a.get(&url).call().map_err(net_err)?.into_string().map_err(|e| e.to_string())?;
    let Some(link) = eqsl_link(&html) else {
        let t = strip_html(&html);
        if t.contains("You have no log entries") || t.contains("no QSLs") {
            return Ok(vec![]);
        }
        return Err(t.find("Error:").map(|p| t[p..].chars().take(160).collect()).unwrap_or_else(|| "réponse inattendue d'eQSL".into()));
    };
    let adi = a.get(&link).call().map_err(net_err)?.into_string().map_err(|e| e.to_string())?;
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
    let txt = agent().get(&url).call().map_err(net_err)?.into_string().map_err(|e| e.to_string())?;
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
        Err(e) => return Err(net_err(e)),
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

/// Décode une réponse QRZ Logbook « CLE=valeur&CLE=valeur » (valeurs encodées comme une URL)
pub fn qrz_parse(body: &str) -> BTreeMap<String, String> {
    let dec = |v: &str| {
        let b = v.as_bytes();
        let mut out = vec![];
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' if i + 2 < b.len() => {
                    let h = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                    match h {
                        Some(c) => {
                            out.push(c);
                            i += 2;
                        }
                        None => out.push(b'%'),
                    }
                }
                c => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).to_string()
    };
    body.trim()
        .split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            Some((k.trim().to_uppercase(), dec(v)))
        })
        .collect()
}

fn qrz_call(key: &str, action: &str, adif: Option<&str>) -> Result<BTreeMap<String, String>, String> {
    let url = std::env::var("ONDELOG_QRZLOG_URL").unwrap_or_else(|_| "https://logbook.qrz.com/api".into());
    let mut form = vec![("KEY", key), ("ACTION", action)];
    if let Some(a) = adif {
        form.push(("ADIF", a));
    }
    let body = form.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&");
    let r = agent()
        .post(&url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body)
        .map_err(|e| match e {
            ureq::Error::Status(c, _) => format!("QRZ Logbook a répondu {c}"),
            e => format!("QRZ Logbook injoignable : {}", net_err(e)),
        })?;
    Ok(qrz_parse(&r.into_string().unwrap_or_default()))
}

fn qrz_reason(m: &BTreeMap<String, String>) -> String {
    let r = m.get("REASON").cloned().unwrap_or_default();
    let l = r.to_lowercase();
    if m.get("RESULT").map(|s| s.as_str()) == Some("AUTH") || l.contains("invalid api key") || l.contains("access denied") {
        "clé QRZ Logbook refusée (vérifiez-la ; envoi réservé aux abonnés XML ou plus)".into()
    } else if r.is_empty() {
        "réponse QRZ Logbook incomprise".into()
    } else {
        r
    }
}

/// Teste la clé : rend l'indicatif du carnet et le nombre de QSO
pub fn qrz_status(key: &str) -> Result<String, String> {
    let m = qrz_call(key.trim(), "STATUS", None)?;
    if m.get("RESULT").map(|s| s.as_str()) != Some("OK") {
        return Err(qrz_reason(&m));
    }
    let call = m.get("CALLSIGN").or(m.get("BOOK_NAME")).cloned().unwrap_or_default();
    let n = m.get("COUNT").cloned().unwrap_or_else(|| "?".into());
    Ok(format!("clé valable : carnet {call}, {n} QSO chez QRZ"))
}

/// Envoie un QSO à QRZ Logbook ; Ok(true) = ajouté, Ok(false) = déjà présent chez QRZ
pub fn qrz_insert(key: &str, q: &Qso) -> Result<bool, String> {
    let adif = crate::adif::export(std::slice::from_ref(q));
    // un seul enregistrement, sans l'en-tête du fichier
    let rec = match adif.to_uppercase().find("<EOH>") {
        Some(i) => adif.get(i + 5..).unwrap_or("").trim().to_string(),
        None => adif.trim().to_string(),
    };
    let m = qrz_call(key.trim(), "INSERT", Some(&rec))?;
    match m.get("RESULT").map(|s| s.as_str()) {
        Some("OK") | Some("REPLACE") => Ok(true),
        _ if m.get("REASON").map(|r| r.to_lowercase().contains("duplicate")).unwrap_or(false) => Ok(false),
        _ => Err(qrz_reason(&m)),
    }
}

/// QRZ Logbook n'accepte qu'un QSO par demande : envoie un par un et rend ceux qui sont passés
fn qrz_upload(cfg: &Settings, qsos: &[Qso]) -> Outcome {
    if cfg.qrz_logbook_key.trim().is_empty() {
        return Outcome::Error(Service::Qrz, "clé QRZ Logbook non renseignée (Paramètres › QSL en ligne)".into());
    }
    let (mut ok, mut dup) = (vec![], 0);
    for q in qsos {
        match qrz_insert(&cfg.qrz_logbook_key, q) {
            Ok(added) => {
                if !added {
                    dup += 1;
                }
                ok.push(q.uuid.clone());
            }
            Err(e) => {
                if ok.is_empty() {
                    return Outcome::Error(Service::Qrz, e);
                }
                let n = ok.len();
                return Outcome::Sent(Service::Qrz, ok, format!("{n} QSO envoyés, puis arrêt : {e}"));
            }
        }
    }
    let n = ok.len();
    let msg = if dup > 0 { format!("{n} QSO envoyés ({dup} y étaient déjà)") } else { format!("{n} QSO envoyés") };
    Outcome::Sent(Service::Qrz, ok, msg)
}

// --- HRDLog.net : un QSO par demande (robot.hrdlog.net/NewEntry.aspx), réponse XML avec <error> en cas d'échec

fn hrdlog_url(page: &str) -> String {
    match std::env::var("ONDELOG_HRDLOG_URL") {
        Ok(u) => format!("{}/{page}", u.trim_end_matches('/')),
        Err(_) => format!("https://robot.hrdlog.net/{page}"),
    }
}

fn hrdlog_post(page: &str, form: &[(&str, &str)]) -> Result<String, String> {
    let body = form.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&");
    let r = agent()
        .post(&hrdlog_url(page))
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body)
        .map_err(|e| match e {
            ureq::Error::Status(c, _) => format!("HRDLog.net a répondu {c}"),
            e => format!("HRDLog.net injoignable : {}", net_err(e)),
        })?;
    Ok(r.into_string().unwrap_or_default())
}

/// Texte de la balise <error> d'une réponse HRDLog.net (None = accepté)
pub fn hrdlog_error(body: &str) -> Option<String> {
    let l = body.to_lowercase();
    let i = l.find("<error>")?;
    let rest = body.get(i + 7..).unwrap_or("");
    let end = rest.to_lowercase().find("</error>").unwrap_or(rest.len());
    Some(rest.get(..end).unwrap_or("").trim().to_string())
}

fn adif_record(q: &Qso) -> String {
    let adif = crate::adif::export(std::slice::from_ref(q));
    match adif.to_uppercase().find("<EOH>") {
        Some(i) => adif.get(i + 5..).unwrap_or("").trim().to_string(),
        None => adif.trim().to_string(),
    }
}

/// Envoie un QSO ; Ok(false) = déjà présent chez HRDLog.net
pub fn hrdlog_insert(cfg: &Settings, q: &Qso) -> Result<bool, String> {
    let rec = adif_record(q);
    let call = cfg.hrdlog_call.trim().to_uppercase();
    let app = format!("OndeLog {}", crate::updater::VERSION);
    let body = hrdlog_post("NewEntry.aspx", &[("Callsign", &call), ("Code", cfg.hrdlog_code.trim()), ("App", &app), ("ADIFData", &rec)])?;
    match hrdlog_error(&body) {
        None => Ok(true),
        Some(e) if { let l = e.to_lowercase(); l.contains("duplicate") || l.contains("already") } => Ok(false),
        Some(e) if e.to_lowercase().contains("code") || e.to_lowercase().contains("callsign") => {
            Err(format!("HRDLog.net refuse l'indicatif ou le code d'envoi ({e})"))
        }
        Some(e) if e.is_empty() => Err("HRDLog.net a refusé le QSO".into()),
        Some(e) => Err(format!("HRDLog.net : {e}")),
    }
}

fn hrdlog_upload(cfg: &Settings, qsos: &[Qso]) -> Outcome {
    if !Service::Hrdlog.configured(cfg) {
        return Outcome::Error(Service::Hrdlog, "indicatif ou code d'envoi HRDLog.net non renseigné (Paramètres › QSL en ligne)".into());
    }
    let (mut ok, mut dup) = (vec![], 0);
    for q in qsos {
        match hrdlog_insert(cfg, q) {
            Ok(added) => {
                if !added {
                    dup += 1;
                }
                ok.push(q.uuid.clone());
            }
            Err(e) => {
                if ok.is_empty() {
                    return Outcome::Error(Service::Hrdlog, e);
                }
                let n = ok.len();
                return Outcome::Sent(Service::Hrdlog, ok, format!("{n} QSO envoyés, puis arrêt : {e}"));
            }
        }
    }
    let n = ok.len();
    let msg = if dup > 0 { format!("{n} QSO envoyés ({dup} y étaient déjà)") } else { format!("{n} QSO envoyés") };
    Outcome::Sent(Service::Hrdlog, ok, msg)
}

/// Statut « On Air » de HRDLog.net : fréquence (Hz) et mode du poste, montrés sur la page du carnet
pub fn hrdlog_onair(cfg: &Settings, freq_mhz: f64, mode: &str) -> Result<(), String> {
    let call = cfg.hrdlog_call.trim().to_uppercase();
    let app = format!("OndeLog {}", crate::updater::VERSION);
    let hz = format!("{}", (freq_mhz * 1e6).round() as u64);
    let body = hrdlog_post("OnAir.aspx", &[("Callsign", &call), ("Code", cfg.hrdlog_code.trim()), ("App", &app), ("Frequency", &hz), ("Mode", mode), ("Radio", " ")])?;
    match hrdlog_error(&body) {
        Some(e) => Err(format!("HRDLog.net : {e}")),
        None => Ok(()),
    }
}

/// Résultat du dernier test de clé QRZ Logbook (None = en cours)
static KEY_TEST: Mutex<Option<Option<Result<String, String>>>> = Mutex::new(None);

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
            Service::Qrz | Service::Hrdlog => Err(String::new()),
        };
        let o = match (svc, r) {
            (Service::Qrz, _) => qrz_upload(&cfg, &qsos),
            (Service::Hrdlog, _) => hrdlog_upload(&cfg, &qsos),
            (_, Ok(m)) => Outcome::Sent(svc, qsos.iter().map(|q| q.uuid.clone()).collect(), m),
            (_, Err(e)) => Outcome::Error(svc, e),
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
    fn erreur_sans_mot_de_passe() {
        let u = "http://127.0.0.1:9/a?login=F0TEST&password=SECRET";
        let e = net_err(agent().get(u).call().unwrap_err());
        assert!(!e.contains("SECRET") && !e.contains("F0TEST"), "{e}");
        // réponse d'erreur du serveur
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let u = format!("http://{}/a?password=SECRET", l.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut c, _) = l.accept().unwrap();
            let _ = c.read(&mut [0u8; 1024]);
            let _ = c.write_all(b"HTTP/1.1 503 Non\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        });
        let e = net_err(agent().get(&u).call().unwrap_err());
        t.join().unwrap();
        assert_eq!(e, "le serveur a répondu 503");
    }

    #[test]
    fn reponse_hrdlog() {
        assert_eq!(hrdlog_error("<?xml version=\"1.0\"?><NewEntryResponse><insert>1</insert></NewEntryResponse>"), None);
        assert_eq!(hrdlog_error("<R><error>Invalid code</error></R>").as_deref(), Some("Invalid code"));
        assert_eq!(hrdlog_error("<R><Error>x</Error></R>").as_deref(), Some("x"));
    }

    #[test]
    fn reponse_qrz_logbook() {
        let m = qrz_parse("RESULT=FAIL&REASON=Unable+to+add%3A+duplicate&EXTENDED=\n");
        assert_eq!(m["RESULT"], "FAIL");
        assert_eq!(m["REASON"], "Unable to add: duplicate");
        assert_eq!(m["EXTENDED"], "");
        let m = qrz_parse("RESULT=OK&LOGID=123&COUNT=1");
        assert_eq!(m["LOGID"], "123");
        assert_eq!(qrz_parse("A=50%")["A"], "50%");
    }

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

/// Envoi automatique des QSO notés
pub struct Auto {
    pub(crate) next: std::time::Instant,
    /// service dont l'envoi en cours a été lancé par l'envoi automatique
    pub(crate) pending: Option<Service>,
    pub(crate) backoff: std::collections::HashMap<Service, std::time::Instant>,
    rr: usize,
    /// dernière erreur par service (pour ne pas répéter le même message)
    pub(crate) errors: std::collections::HashMap<Service, String>,
    /// retours du réseau déjà pris en compte (netstate::reconnections)
    back: i64,
    /// HRDLog.net « On Air » : dernier envoi (kHz, mode, moment) et envoi en cours
    onair: Option<(u64, String, std::time::Instant)>,
    onair_busy: Arc<std::sync::atomic::AtomicBool>,
}

impl Default for Auto {
    fn default() -> Self {
        Auto { next: std::time::Instant::now(), pending: None, backoff: Default::default(), rr: 0, errors: Default::default(), back: 0, onair: None, onair_busy: Default::default() }
    }
}

/// QSO que l'envoi automatique doit envoyer à ce service
pub fn auto_todo(svc: Service, cfg: &Settings, qsos: &[Qso], now_ms: i64) -> Vec<Qso> {
    let Some(since) = cfg.auto_since.get(svc.key()) else { return vec![] };
    let (sf, _) = svc.sent_fields();
    qsos.iter()
        .filter(|q| {
            !q.deleted
                && q.start.as_str() >= since.as_str()
                && ex(q, sf) != "Y"
                // laisse 20 s pour compléter la ligne (nom, locator…) ; le PC qui a noté le QSO envoie le premier
                && now_ms - q.updated_at >= 20_000
                && (q.updated_by == cfg.device_id || now_ms - q.updated_at >= 600_000)
        })
        .take(50)
        .cloned()
        .collect()
}

/// QSO en attente d'envoi automatique vers ce service (tous, sans le délai de 20 s)
pub fn auto_waiting(svc: Service, cfg: &Settings, qsos: &[Qso]) -> usize {
    let Some(since) = cfg.auto_since.get(svc.key()) else { return 0 };
    let (sf, _) = svc.sent_fields();
    qsos.iter().filter(|q| !q.deleted && q.start.as_str() >= since.as_str() && ex(q, sf) != "Y").count()
}

impl super::App {
    /// Envoi automatique : appelé à chaque image, agit toutes les 5 s au plus
    pub(crate) fn qslnet_auto(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        if now < self.qauto.next || self.qslnet.running.lock().unwrap().is_some() {
            return;
        }
        self.qauto.next = now + std::time::Duration::from_secs(5);
        // hors ligne : les QSO attendent ; au retour du réseau, on réessaie tout de suite
        if !crate::netstate::online() {
            return;
        }
        if crate::netstate::reconnections() != self.qauto.back {
            self.qauto.back = crate::netstate::reconnections();
            self.qauto.backoff.clear();
            self.qauto.errors.clear();
        }
        let cfg = self.shared.settings();
        let now_ms = chrono::Utc::now().timestamp_millis();
        for i in 0..ALL.len() {
            let svc = ALL[(self.qauto.rr + i) % ALL.len()];
            if !svc.auto(&cfg) || !svc.configured(&cfg) || self.qauto.backoff.get(&svc).map(|t| now < *t).unwrap_or(false) {
                continue;
            }
            let todo = auto_todo(svc, &cfg, &self.qsos, now_ms);
            if todo.is_empty() {
                continue;
            }
            self.qauto.rr = (self.qauto.rr + i + 1) % ALL.len();
            self.qauto.pending = Some(svc);
            start_upload(&self.qslnet, svc, cfg, todo, ctx.clone());
            return;
        }
    }

    /// HRDLog.net « On Air » : fréquence et mode du poste, à chaque changement (au plus toutes les 15 s)
    /// et toutes les 10 minutes tant que le poste est relié
    pub(crate) fn hrdlog_onair_tick(&mut self) {
        use std::sync::atomic::Ordering;
        let cfg = self.shared.settings();
        if !cfg.hrdlog_onair || !Service::Hrdlog.configured(&cfg) || !crate::netstate::online() || self.qauto.onair_busy.load(Ordering::Relaxed) {
            return;
        }
        let Some((f, m)) = self.shared.status.lock().unwrap().rig.as_ref().map(|r| (r.freq, r.mode.clone())) else { return };
        if f <= 0.0 {
            return;
        }
        let khz = (f * 1000.0).round() as u64;
        let mode = crate::bands::hamlib_mode(&m).to_string();
        let now = std::time::Instant::now();
        let due = match &self.qauto.onair {
            None => true,
            Some((k, md, t)) if *k != khz || *md != mode => now.duration_since(*t).as_secs() >= 15,
            Some((_, _, t)) => now.duration_since(*t).as_secs() >= 600,
        };
        if !due {
            return;
        }
        self.qauto.onair = Some((khz, mode.clone(), now));
        let busy = self.qauto.onair_busy.clone();
        busy.store(true, Ordering::Relaxed);
        std::thread::spawn(move || {
            if let Err(e) = hrdlog_onair(&cfg, f, &mode) {
                eprintln!("HRDLog On Air : {e}");
            }
            busy.store(false, Ordering::Relaxed);
        });
    }

    /// Entrées du menu QSL
    pub(crate) fn qslnet_menu(&mut self, ui: &mut egui::Ui) {
        let busy = self.qslnet.running.lock().unwrap().clone();
        if let Some(b) = &busy {
            ui.label(RichText::new(crate::i18n::tr(b)).color(theme::CYAN()));
        }
        let targets = self.targets();
        for svc in [Service::Lotw, Service::Eqsl, Service::Clublog, Service::Qrz, Service::Hrdlog] {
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
                self.qauto.pending = None;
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
                self.qauto.pending = None;
                start_download(&self.qslnet, svc, self.shared.settings(), ui.ctx().clone());
            }
        }
    }

    /// Applique les résultats des envois et téléchargements
    pub(crate) fn qslnet_poll(&mut self) {
        let done: Vec<Outcome> = std::mem::take(&mut *self.qslnet.done.lock().unwrap());
        for o in done {
            let auto = self.qauto.pending.take();
            match o {
                Outcome::Error(svc, e) => {
                    if auto == Some(svc) {
                        // nouvel essai dans 10 min ; le message n'est montré qu'une fois
                        self.qauto.backoff.insert(svc, std::time::Instant::now() + std::time::Duration::from_secs(600));
                        if self.qauto.errors.get(&svc) != Some(&e) {
                            self.toast(format!("Envoi automatique {} : {e} (nouvel essai dans 10 min)", svc.name()));
                        }
                        self.qauto.errors.insert(svc, e);
                    } else {
                        self.toast(format!("{} : {e}", svc.name()));
                    }
                }
                Outcome::Sent(svc, uuids, msg) => {
                    if auto == Some(svc) {
                        self.qauto.errors.remove(&svc);
                        self.qauto.backoff.remove(&svc);
                    }
                    let calls: Vec<String> = self.qsos.iter().filter(|q| uuids.contains(&q.uuid)).map(|q| q.call.clone()).take(3).collect();
                    let (sf, sd) = svc.sent_fields();
                    let set: std::collections::HashSet<String> = uuids.into_iter().collect();
                    let today = chrono::Utc::now().format("%Y%m%d").to_string();
                    let list: Vec<Qso> = self.qsos.iter().filter(|q| set.contains(&q.uuid)).cloned().collect();
                    let n = self.save_changes(list, |q| {
                        q.extra.insert(sf.into(), "Y".into());
                        q.extra.insert(sd.into(), today.clone());
                    });
                    if auto == Some(svc) {
                        let more = if n > calls.len() { "…" } else { "" };
                        self.toast(format!("Envoyé automatiquement à {} : {}{more}", svc.name(), calls.join(", ")));
                    } else {
                        self.toast(format!("{} : {msg} · {n} QSO marqués envoyés", svc.name()));
                    }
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
    theme::section(ui, "QRZ Logbook");
    egui::Grid::new("q_qrzlog").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Clé API du carnet"));
        ui.horizontal(|ui| {
            pw(ui, &mut s.qrz_logbook_key);
            let running = matches!(*KEY_TEST.lock().unwrap(), Some(None));
            if ui.add_enabled(!running && !s.qrz_logbook_key.trim().is_empty(), egui::Button::new(crate::i18n::tr("Tester la clé"))).clicked() {
                *KEY_TEST.lock().unwrap() = Some(None);
                let (key, ctx) = (s.qrz_logbook_key.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let r = qrz_status(&key);
                    *KEY_TEST.lock().unwrap() = Some(Some(r));
                    ctx.request_repaint();
                });
            }
            if running {
                ui.spinner();
            }
        });
        ui.end_row();
    });
    if let Some(Some(r)) = &*KEY_TEST.lock().unwrap() {
        match r {
            Ok(m) => ui.colored_label(theme::GREEN(), crate::i18n::tr(m)),
            Err(e) => ui.colored_label(theme::RED(), crate::i18n::tr(e)),
        };
    }
    ui.label(RichText::new(crate::i18n::tr("Sur qrz.com : Logbook, puis Settings (en bas à gauche du carnet) : la clé est sous « API Access Key ». Ce n'est pas le mot de passe de recherche. QRZ n'accepte l'envoi par logiciel qu'avec un abonnement XML ou plus.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    theme::section(ui, "HRDLog.net");
    egui::Grid::new("q_hrdlog").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Indicatif du carnet"));
        tx(ui, &mut s.hrdlog_call, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Code d'envoi (Upload code)"));
        pw(ui, &mut s.hrdlog_code);
        ui.end_row();
    });
    ui.checkbox(&mut s.hrdlog_onair, crate::i18n::tr("Afficher « On Air » sur HRDLog.net (fréquence et mode du poste)"));
    ui.label(RichText::new(crate::i18n::tr("Sur hrdlog.net : le « Upload code » est envoyé par e-mail à l'inscription et visible dans le profil. Ce n'est pas le mot de passe du site.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    theme::section(ui, "Envoi automatique des QSO notés");
    ui.label(RichText::new(crate::i18n::tr("Chaque QSO noté sur ce PC part tout seul, environ 20 secondes après avoir été noté (le temps de compléter la ligne), puis est marqué envoyé. Seuls les QSO notés après la mise en route sont concernés : pour l'ancien carnet, utilisez le menu QSL. Sans Internet, l'envoi attend et repart dès que possible.")).small().color(theme::MUTED()));
    for svc in ALL {
        ui.horizontal(|ui| {
            let was = svc.auto(s);
            let mut on = was;
            ui.checkbox(&mut on, crate::i18n::tr(format!("Envoyer automatiquement à {}", svc.name())));
            if on != was {
                *svc.auto_mut(s) = on;
                if on {
                    s.auto_since.insert(svc.key().into(), chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string());
                }
            }
            if on {
                if !svc.configured(s) {
                    ui.colored_label(theme::ORANGE(), crate::i18n::tr("réglages ci-dessus à compléter"));
                } else if let Some(d) = s.auto_since.get(svc.key()) {
                    ui.label(RichText::new(crate::i18n::tr(format!("QSO notés depuis le {} UTC", d.get(..16).unwrap_or(d)))).small().color(theme::MUTED()));
                }
            }
        });
    }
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
